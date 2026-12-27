// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Safe chunked file transfer with BLAKE3 integrity verification, pause/resume support,
//! and strict path-traversal / Windows-reserved-name protections.
//! Never executes OS file access until the host checks `Session::authorize(Action::Files)`.

use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub const MAX_CHUNK_BYTES: usize = 256 * 1024;
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB safety limit
pub const MAX_FILENAME_BYTES: usize = 128;

const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileOffer {
    pub transfer_id: u64,
    pub file_name: String,
    pub total_bytes: u64,
    pub blake3_digest: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChunk {
    pub transfer_id: u64,
    pub offset: u64,
    pub chunk_hash: [u8; 32],
    pub data: Vec<u8>,
}

/// Validates a single flat filename (no directories, no traversal, no reserved Windows device names).
pub fn sanitize_file_name(name: &str) -> Result<String, &'static str> {
    if name.is_empty() || name.len() > MAX_FILENAME_BYTES {
        return Err("Nombre de archivo vacío o demasiado largo");
    }
    if name == "." || name == ".." {
        return Err("Nombre de archivo inválido");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("Nombre de archivo no puede terminar en punto o espacio");
    }
    if name.chars().any(|c| {
        matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
    }) {
        return Err("El nombre contiene caracteres no permitidos");
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    if WINDOWS_RESERVED.contains(&stem.as_str()) {
        return Err("Nombre de dispositivo reservado en Windows");
    }
    Ok(name.to_owned())
}

/// Resolves a sanitized filename inside `root`, rejecting escapes via symlinks.
pub fn resolve_safe_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    let safe = sanitize_file_name(name)?;
    let canon_root = fs::canonicalize(root)
        .map_err(|e| format!("No se pudo resolver la carpeta destino: {e}"))?;
    let target = canon_root.join(&safe);
    if target.parent() != Some(canon_root.as_path()) {
        return Err("Ruta fuera del directorio autorizado".into());
    }
    if target.exists() {
        let meta = fs::symlink_metadata(&target).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err("No se permite escribir sobre enlaces simbólicos".into());
        }
    }
    Ok(target)
}

/// Streams a file from disk in bounded chunks without buffering the whole file in RAM.
pub struct FileSender {
    file: File,
    offer: FileOffer,
    offset: u64,
}
impl FileSender {
    pub fn open(transfer_id: u64, path: &Path) -> Result<Self, String> {
        let meta = fs::symlink_metadata(path).map_err(|e| format!("Archivo no accesible: {e}"))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err("Solo se permiten archivos regulares".into());
        }
        let total_bytes = meta.len();
        if total_bytes > MAX_FILE_BYTES {
            return Err("El archivo supera el límite de 2 GiB".into());
        }
        let raw_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Nombre de archivo inválido")?;
        let file_name = sanitize_file_name(raw_name)?;
        let mut file = File::open(path).map_err(|e| format!("No se pudo abrir archivo: {e}"))?;
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; MAX_CHUNK_BYTES];
        loop {
            let n = file.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        Ok(Self {
            file,
            offer: FileOffer {
                transfer_id,
                file_name,
                total_bytes,
                blake3_digest: *hasher.finalize().as_bytes(),
            },
            offset: 0,
        })
    }
    pub fn offer(&self) -> &FileOffer {
        &self.offer
    }
    /// Seeks to `offset` so interrupted transfers resume cleanly.
    pub fn resume_at(&mut self, offset: u64) -> Result<(), String> {
        if offset > self.offer.total_bytes {
            return Err("Offset de reanudación fuera de rango".into());
        }
        self.file
            .seek(SeekFrom::Start(offset))
            .map_err(|e| e.to_string())?;
        self.offset = offset;
        Ok(())
    }
    pub fn next_chunk(&mut self) -> Result<Option<FileChunk>, String> {
        if self.offset >= self.offer.total_bytes {
            return Ok(None);
        }
        let remaining = (self.offer.total_bytes - self.offset).min(MAX_CHUNK_BYTES as u64) as usize;
        let mut data = vec![0u8; remaining];
        self.file.read_exact(&mut data).map_err(|e| e.to_string())?;
        let chunk_hash = *blake3::hash(&data).as_bytes();
        let offset = self.offset;
        self.offset += data.len() as u64;
        Ok(Some(FileChunk {
            transfer_id: self.offer.transfer_id,
            offset,
            chunk_hash,
            data,
        }))
    }
}

/// Receives chunks into `<file_name>.part`, verifies per-chunk and final BLAKE3 digests,
/// and atomically renames to the target path only after full verification passes.
pub struct FileReceiver {
    offer: FileOffer,
    final_path: PathBuf,
    part_path: PathBuf,
    file: File,
    received_bytes: u64,
    overwrite: bool,
    completed: bool,
}
impl FileReceiver {
    pub fn create(root: &Path, offer: FileOffer, overwrite: bool) -> Result<Self, String> {
        if offer.total_bytes > MAX_FILE_BYTES {
            return Err("El archivo supera el límite de 2 GiB".into());
        }
        let final_path = resolve_safe_path(root, &offer.file_name)?;
        if final_path.exists() && !overwrite {
            return Err("El archivo destino ya existe".into());
        }
        let part_name = format!(".{}.codedesk-{}.part", offer.file_name, offer.transfer_id);
        let part_path = final_path
            .parent()
            .ok_or("Directorio destino inválido")?
            .join(part_name);
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&part_path)
            .map_err(|e| format!("No se pudo abrir archivo temporal: {e}"))?;
        let existing_len = file.metadata().map_err(|e| e.to_string())?.len();
        let received_bytes = if existing_len <= offer.total_bytes {
            file.seek(SeekFrom::Start(existing_len))
                .map_err(|e| e.to_string())?;
            existing_len
        } else {
            file.set_len(0).map_err(|e| e.to_string())?;
            file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
            0
        };
        Ok(Self {
            offer,
            final_path,
            part_path,
            file,
            received_bytes,
            overwrite,
            completed: false,
        })
    }
    pub fn resume_offset(&self) -> u64 {
        self.received_bytes
    }
    pub fn write_chunk(&mut self, chunk: &FileChunk) -> Result<bool, String> {
        if self.completed {
            return Err("La transferencia ya terminó".into());
        }
        if chunk.transfer_id != self.offer.transfer_id {
            return Err("ID de transferencia no coincide".into());
        }
        if chunk.data.is_empty() || chunk.data.len() > MAX_CHUNK_BYTES {
            return Err("Tamaño de bloque inválido".into());
        }
        if chunk.offset != self.received_bytes {
            return Err(format!(
                "Offset fuera de orden: se esperaba {}, llegó {}",
                self.received_bytes, chunk.offset
            ));
        }
        let next_total = self
            .received_bytes
            .checked_add(chunk.data.len() as u64)
            .ok_or("Desbordamiento de tamaño")?;
        if next_total > self.offer.total_bytes {
            return Err("El bloque excede el tamaño declarado".into());
        }
        let actual_hash = blake3::hash(&chunk.data);
        if actual_hash.as_bytes() != &chunk.chunk_hash {
            return Err("Integridad del bloque inválida (hash BLAKE3)".into());
        }
        self.file
            .write_all(&chunk.data)
            .map_err(|e| format!("Error escribiendo bloque: {e}"))?;
        self.received_bytes = next_total;
        Ok(self.received_bytes == self.offer.total_bytes)
    }
    /// Verifies the full-file BLAKE3 digest and atomically publishes the destination file.
    pub fn finalize(mut self) -> Result<PathBuf, String> {
        if self.received_bytes != self.offer.total_bytes {
            return Err("Transferencia incompleta".into());
        }
        self.file.flush().map_err(|e| e.to_string())?;
        self.file
            .seek(SeekFrom::Start(0))
            .map_err(|e| e.to_string())?;
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; MAX_CHUNK_BYTES];
        loop {
            let n = self.file.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        if hasher.finalize().as_bytes() != &self.offer.blake3_digest {
            drop(self.file);
            let _ = fs::remove_file(&self.part_path);
            return Err("El hash BLAKE3 final no coincide; archivo temporal eliminado".into());
        }
        drop(self.file);
        if self.final_path.exists() && self.overwrite {
            let _ = fs::remove_file(&self.final_path);
        }
        fs::rename(&self.part_path, &self.final_path)
            .map_err(|e| format!("No se pudo publicar el archivo final: {e}"))?;
        self.completed = true;
        Ok(self.final_path)
    }
    pub fn cancel(self) {
        drop(self.file);
        let _ = fs::remove_file(&self.part_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "codedesk-files-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_traversal_and_windows_reserved_names() {
        for bad in [
            "",
            ".",
            "..",
            "../secret.txt",
            "dir/file.txt",
            "dir\\file.txt",
            "C:file.txt",
            "CON",
            "nul.txt",
            "COM1.log",
            "trail.",
            "trail ",
        ] {
            assert!(
                sanitize_file_name(bad).is_err(),
                "expected error for {bad:?}"
            );
        }
        assert_eq!(
            sanitize_file_name("informe_ñandú.pdf").unwrap(),
            "informe_ñandú.pdf"
        );
    }

    #[test]
    fn roundtrip_resume_and_corrupt_chunk_detection() {
        let root = temp_dir("rt");
        let src = root.join("muestra.bin");
        let out_dir = root.join("dst");
        fs::create_dir_all(&out_dir).unwrap();
        let data: Vec<u8> = (0..(MAX_CHUNK_BYTES * 2 + 1234))
            .map(|i| (i * 31 % 251) as u8)
            .collect();
        fs::write(&src, &data).unwrap();

        let mut sender = FileSender::open(77, &src).unwrap();
        let offer = sender.offer().clone();

        // Write first chunk then simulate interruption and resume from offset!
        let mut rx1 = FileReceiver::create(&out_dir, offer.clone(), false).unwrap();
        let c0 = sender.next_chunk().unwrap().unwrap();
        assert!(!rx1.write_chunk(&c0).unwrap());
        drop(rx1);

        let mut rx2 = FileReceiver::create(&out_dir, offer, false).unwrap();
        assert_eq!(rx2.resume_offset(), MAX_CHUNK_BYTES as u64);
        sender.resume_at(rx2.resume_offset()).unwrap();

        let mut c1 = sender.next_chunk().unwrap().unwrap();
        let orig = c1.data[0];
        c1.data[0] ^= 0xFF; // corrupt 1 bit
        assert!(rx2.write_chunk(&c1).is_err());
        c1.data[0] = orig;
        assert!(!rx2.write_chunk(&c1).unwrap());

        let c2 = sender.next_chunk().unwrap().unwrap();
        assert!(rx2.write_chunk(&c2).unwrap());
        let published = rx2.finalize().unwrap();
        assert_eq!(fs::read(published).unwrap(), data);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mismatched_final_digest_deletes_temp_file() {
        let root = temp_dir("badhash");
        let out_dir = root.join("dst");
        fs::create_dir_all(&out_dir).unwrap();
        let offer = FileOffer {
            transfer_id: 9,
            file_name: "test.txt".into(),
            total_bytes: 4,
            blake3_digest: [0xAA; 32],
        };
        let mut rx = FileReceiver::create(&out_dir, offer, false).unwrap();
        let part = rx.part_path.clone();
        let chunk = FileChunk {
            transfer_id: 9,
            offset: 0,
            chunk_hash: *blake3::hash(b"hola").as_bytes(),
            data: b"hola".to_vec(),
        };
        assert!(rx.write_chunk(&chunk).unwrap());
        assert!(rx.finalize().is_err());
        assert!(!part.exists());
        assert!(!out_dir.join("test.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
