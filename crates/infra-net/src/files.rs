// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Low-priority reliable QUIC file transfer built on `codedesk-protocol::WireFileMessage`
//! and `codedesk-infra-files` (256 KiB chunks, BLAKE3 integrity, resume offsets, path guards).
//! Never touches the destination filesystem unless `codedesk_application::authorize_file_transfer` passes.

use codedesk_application::authorize_file_transfer;
use codedesk_domain::Session;
use codedesk_infra_files::{FileChunk, FileOffer, FileReceiver, FileSender};
use codedesk_protocol::WireFileMessage;
use iroh::endpoint::{RecvStream, SendStream};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;

const STREAM_TIMEOUT: Duration = Duration::from_secs(15);

async fn write_file_msg(send: &mut SendStream, msg: &WireFileMessage) -> Result<(), String> {
    let encoded = msg.encode().map_err(|e| e.to_string())?;
    timeout(STREAM_TIMEOUT, send.write_all(&encoded))
        .await
        .map_err(|_| "Timeout enviando bloque de archivo".to_string())?
        .map_err(|e| format!("Error enviando archivo: {e}"))
}

async fn read_file_msg(recv: &mut RecvStream, stage: &str) -> Result<WireFileMessage, String> {
    let mut header = [0u8; 6];
    timeout(STREAM_TIMEOUT, recv.read_exact(&mut header))
        .await
        .map_err(|_| format!("Timeout leyendo cabecera de archivo ({stage})"))?
        .map_err(|e| format!("Error leyendo cabecera de archivo ({stage}): {e}"))?;
    let payload_len = WireFileMessage::decode_header(header).map_err(|e| e.to_string())?;
    // payload_len was strictly validated against MAX_FILE_CHUNK_BYTES + 128 before allocating.
    let mut payload = vec![0u8; payload_len];
    timeout(STREAM_TIMEOUT, recv.read_exact(&mut payload))
        .await
        .map_err(|_| format!("Timeout leyendo payload de archivo ({stage})"))?
        .map_err(|e| format!("Error leyendo payload de archivo ({stage}): {e}"))?;
    WireFileMessage::decode_payload(&payload).map_err(|e| e.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferSummary {
    pub transfer_id: u64,
    pub total_bytes: u64,
    pub resumed_from: u64,
    pub bytes_transferred: u64,
}

/// Sends a regular file over a dedicated low-priority QUIC stream with resume support.
pub async fn send_file_stream(
    send: &mut SendStream,
    recv: &mut RecvStream,
    transfer_id: u64,
    source_path: &Path,
) -> Result<TransferSummary, String> {
    send_file_stream_with_progress(send, recv, transfer_id, source_path, |_, _, _| {}).await
}

/// Progress counts bytes written to QUIC, not receiver verification. Only the
/// returned summary confirms that the receiver finalized and verified the file.
pub async fn send_file_stream_with_progress(
    send: &mut SendStream,
    recv: &mut RecvStream,
    transfer_id: u64,
    source_path: &Path,
    mut progress: impl FnMut(&str, u64, u64) + Send,
) -> Result<TransferSummary, String> {
    let _ = send.set_priority(-10);
    let mut sender = FileSender::open(transfer_id, source_path)?;
    let offer = sender.offer().clone();
    write_file_msg(
        send,
        &WireFileMessage::Offer {
            transfer_id: offer.transfer_id,
            file_name: offer.file_name,
            total_bytes: offer.total_bytes,
            blake3_digest: offer.blake3_digest,
        },
    )
    .await?;

    let resume_offset = match read_file_msg(recv, "Accept").await? {
        WireFileMessage::Accept {
            transfer_id: id,
            resume_offset,
        } if id == transfer_id => resume_offset,
        WireFileMessage::Cancel { .. } => {
            return Err("El receptor rechazó o canceló la transferencia".into());
        }
        other => return Err(format!("Respuesta de archivo inesperada: {other:?}")),
    };
    sender.resume_at(resume_offset)?;
    progress("transferring", resume_offset, offer.total_bytes);
    let mut bytes_transferred = 0u64;
    while let Some(chunk) = sender.next_chunk()? {
        bytes_transferred += chunk.data.len() as u64;
        write_file_msg(
            send,
            &WireFileMessage::Chunk {
                transfer_id: chunk.transfer_id,
                offset: chunk.offset,
                chunk_hash: chunk.chunk_hash,
                data: chunk.data,
            },
        )
        .await?;
        progress(
            "transferring",
            resume_offset + bytes_transferred,
            offer.total_bytes,
        );
    }
    progress("verifying", offer.total_bytes, offer.total_bytes);
    match read_file_msg(recv, "Complete").await? {
        WireFileMessage::Complete {
            transfer_id: id,
            ok: true,
        } if id == transfer_id => Ok(TransferSummary {
            transfer_id,
            total_bytes: offer.total_bytes,
            resumed_from: resume_offset,
            bytes_transferred,
        }),
        WireFileMessage::Complete { ok: false, .. } => {
            Err("El receptor detectó un error de integridad al cerrar".into())
        }
        WireFileMessage::Cancel { .. } => Err("Transferencia cancelada por el receptor".into()),
        other => Err(format!("Cierre de archivo inesperado: {other:?}")),
    }
}

/// Receives a file into `dest_dir` over a dedicated low-priority QUIC stream.
/// Verifies `Action::Files` permission BEFORE touching the filesystem.
pub async fn receive_file_stream(
    session: &Session,
    send: &mut SendStream,
    recv: &mut RecvStream,
    dest_dir: &Path,
    overwrite: bool,
) -> Result<(PathBuf, TransferSummary), String> {
    let _ = send.set_priority(-10);
    if let Err(err) = authorize_file_transfer(session) {
        let _ = write_file_msg(send, &WireFileMessage::Cancel { transfer_id: 0 }).await;
        let _ = send.finish();
        return Err(err);
    }
    let offer = match read_file_msg(recv, "Offer").await? {
        WireFileMessage::Offer {
            transfer_id,
            file_name,
            total_bytes,
            blake3_digest,
        } => FileOffer {
            transfer_id,
            file_name,
            total_bytes,
            blake3_digest,
        },
        other => return Err(format!("Se esperaba FileOffer, llegó {other:?}")),
    };
    let transfer_id = offer.transfer_id;
    let total_bytes = offer.total_bytes;
    let mut receiver = match FileReceiver::create(dest_dir, offer, overwrite) {
        Ok(r) => r,
        Err(err) => {
            let _ = write_file_msg(send, &WireFileMessage::Cancel { transfer_id }).await;
            return Err(err);
        }
    };
    let resumed_from = receiver.resume_offset();
    write_file_msg(
        send,
        &WireFileMessage::Accept {
            transfer_id,
            resume_offset: resumed_from,
        },
    )
    .await?;

    let mut bytes_transferred = 0u64;
    let mut done = resumed_from == total_bytes;
    while !done {
        match read_file_msg(recv, "Chunk").await? {
            WireFileMessage::Chunk {
                transfer_id: id,
                offset,
                chunk_hash,
                data,
            } => {
                let len = data.len() as u64;
                let chunk = FileChunk {
                    transfer_id: id,
                    offset,
                    chunk_hash,
                    data,
                };
                match receiver.write_chunk(&chunk) {
                    Ok(finished) => {
                        bytes_transferred += len;
                        done = finished;
                    }
                    Err(err) => {
                        receiver.cancel();
                        let _ = write_file_msg(
                            send,
                            &WireFileMessage::Complete {
                                transfer_id,
                                ok: false,
                            },
                        )
                        .await;
                        return Err(err);
                    }
                }
            }
            WireFileMessage::Cancel { .. } => {
                receiver.cancel();
                return Err("Transferencia cancelada por el emisor".into());
            }
            other => {
                receiver.cancel();
                return Err(format!(
                    "Mensaje inesperado durante transferencia: {other:?}"
                ));
            }
        }
    }
    match receiver.finalize() {
        Ok(path) => {
            write_file_msg(
                send,
                &WireFileMessage::Complete {
                    transfer_id,
                    ok: true,
                },
            )
            .await?;
            let _ = send.finish();
            Ok((
                path,
                TransferSummary {
                    transfer_id,
                    total_bytes,
                    resumed_from,
                    bytes_transferred,
                },
            ))
        }
        Err(err) => {
            let _ = write_file_msg(
                send,
                &WireFileMessage::Complete {
                    transfer_id,
                    ok: false,
                },
            )
            .await;
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codedesk_domain::{DeviceId, Permissions};
    use codedesk_infra_files::MAX_CHUNK_BYTES;
    use codedesk_protocol::ALPN;
    use iroh::{Endpoint, endpoint::presets};
    use std::fs;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "codedesk-net-files-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn active_session(perms: Permissions) -> Session {
        let local = DeviceId::parse("482917305").unwrap();
        let peer = DeviceId::parse("731204556").unwrap();
        let mut s = Session::request(&local, peer, perms).unwrap();
        s.authenticate().unwrap();
        s.accept(perms).unwrap();
        s
    }

    #[tokio::test]
    async fn iroh_file_transfer_resumes_and_verifies_blake3() {
        let root = temp_dir("resume");
        let src = root.join("paquete_ñ.bin");
        let dst = root.join("dst");
        fs::create_dir_all(&dst).unwrap();
        let data: Vec<u8> = (0..(MAX_CHUNK_BYTES * 2 + 4096))
            .map(|i| ((i * 17) % 253) as u8)
            .collect();
        fs::write(&src, &data).unwrap();
        // Pre-seed the first chunk as a simulated prior partial download.
        let part = dst.join(".paquete_ñ.bin.codedesk-101.part");
        fs::write(&part, &data[..MAX_CHUNK_BYTES]).unwrap();

        let host_ep = Endpoint::builder(presets::Minimal)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let host_ep_server = host_ep.clone();
        let client_ep = Endpoint::builder(presets::Minimal)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let addr = host_ep.addr();
        let dst_clone = dst.clone();
        let server = tokio::spawn(async move {
            let conn = host_ep_server.accept().await.unwrap().await.unwrap();
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            let session = active_session(Permissions::FILES);
            let res = receive_file_stream(&session, &mut send, &mut recv, &dst_clone, false)
                .await
                .unwrap();
            // Keep connection alive until peer receives Complete and closes cleanly.
            let _ = timeout(Duration::from_secs(3), conn.closed()).await;
            res
        });

        let conn = client_ep.connect(addr, ALPN).await.unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        let mut progress = Vec::new();
        let sent = send_file_stream_with_progress(
            &mut send,
            &mut recv,
            101,
            &src,
            |phase, bytes, total| {
                progress.push((phase.to_owned(), bytes, total));
            },
        )
        .await
        .unwrap();
        assert_eq!(
            progress.first().unwrap(),
            &(
                "transferring".into(),
                MAX_CHUNK_BYTES as u64,
                data.len() as u64
            )
        );
        assert_eq!(
            progress.last().unwrap(),
            &("verifying".into(), data.len() as u64, data.len() as u64)
        );
        assert!(progress.windows(2).all(|pair| pair[0].1 <= pair[1].1));
        conn.close(0u32.into(), b"done");
        let (path, rx_summary) = server.await.unwrap();
        assert_eq!(sent.resumed_from, MAX_CHUNK_BYTES as u64);
        assert_eq!(
            sent.bytes_transferred,
            (data.len() - MAX_CHUNK_BYTES) as u64
        );
        assert_eq!(rx_summary, sent);
        assert_eq!(fs::read(path).unwrap(), data);
        assert!(!part.exists());

        client_ep.close().await;
        host_ep.close().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn iroh_file_transfer_denied_without_files_permission() {
        let root = temp_dir("denied");
        let src = root.join("secreto.txt");
        let dst = root.join("dst");
        fs::create_dir_all(&dst).unwrap();
        fs::write(&src, b"no-autorizado").unwrap();

        let host_ep = Endpoint::builder(presets::Minimal)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let host_ep_server = host_ep.clone();
        let client_ep = Endpoint::builder(presets::Minimal)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let addr = host_ep.addr();
        let dst_clone = dst.clone();
        let server = tokio::spawn(async move {
            let conn = host_ep_server.accept().await.unwrap().await.unwrap();
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            let view_only = active_session(Permissions::VIEW);
            let res =
                receive_file_stream(&view_only, &mut send, &mut recv, &dst_clone, false).await;
            let _ = timeout(Duration::from_secs(3), conn.closed()).await;
            res
        });

        let conn = client_ep.connect(addr, ALPN).await.unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        assert!(
            send_file_stream(&mut send, &mut recv, 5, &src)
                .await
                .is_err()
        );
        conn.close(0u32.into(), b"done");
        assert!(server.await.unwrap().is_err());
        assert!(fs::read_dir(&dst).unwrap().next().is_none());

        client_ep.close().await;
        host_ep.close().await;
        let _ = fs::remove_dir_all(&root);
    }
}
