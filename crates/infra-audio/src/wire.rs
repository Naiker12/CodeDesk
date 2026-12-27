// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Framing helpers connecting [`AudioCodec`], [`guard_audio_frame`], [`JitterBuffer`], and
//! [`codedesk_protocol::WireAudioHeader`] for transport over QUIC datagrams or uni streams.

use crate::{AudioCodec, AudioFrame, EncodedAudio, JitterBuffer, guard_audio_frame};
use codedesk_domain::Session;
use codedesk_protocol::{AUDIO_HEADER_LEN, MAX_AUDIO_PACKET_BYTES, WireAudioHeader};

/// Encodes an authorized [`AudioFrame`] into `[WireAudioHeader (24 B)][codec payload]`.
pub fn encode_audio_packet<C: AudioCodec>(
    session: &Session,
    codec: &mut C,
    frame: &AudioFrame,
    seq: u32,
    timestamp_ms: u64,
) -> Result<Vec<u8>, String> {
    guard_audio_frame(session, frame)?;
    let encoded = codec.encode(frame)?;
    let payload_len = u16::try_from(encoded.bytes.len())
        .map_err(|_| "Paquete de audio supera el tamaño máximo de cabecera".to_owned())?;
    let header = WireAudioHeader {
        codec: encoded.codec,
        channels: encoded.channels,
        sample_rate: encoded.sample_rate,
        seq,
        timestamp_ms,
        samples_per_channel: encoded.samples_per_channel,
        payload_len,
    };
    let header_bytes = header.encode()?;
    let mut packet = Vec::with_capacity(AUDIO_HEADER_LEN + encoded.bytes.len());
    packet.extend_from_slice(&header_bytes);
    packet.extend_from_slice(&encoded.bytes);
    Ok(packet)
}

/// Validates and splits a wire audio packet back into its [`WireAudioHeader`] and [`EncodedAudio`].
pub fn decode_audio_packet(raw: &[u8]) -> Result<(WireAudioHeader, EncodedAudio), &'static str> {
    if raw.len() < AUDIO_HEADER_LEN {
        return Err("Cabecera de audio truncada");
    }
    let header_bytes: [u8; AUDIO_HEADER_LEN] = raw[..AUDIO_HEADER_LEN].try_into().unwrap();
    let header = WireAudioHeader::decode(&header_bytes)?;
    let payload_len = header.payload_len as usize;
    if payload_len > MAX_AUDIO_PACKET_BYTES || raw.len() != AUDIO_HEADER_LEN + payload_len {
        return Err("Longitud de paquete de audio inconsistente con cabecera");
    }
    let encoded = EncodedAudio {
        codec: header.codec,
        sample_rate: header.sample_rate,
        channels: header.channels,
        samples_per_channel: header.samples_per_channel,
        bytes: raw[AUDIO_HEADER_LEN..].to_vec(),
    };
    Ok((header, encoded))
}

/// Decodes a wire packet and pushes the resulting PCM frame into a bounded [`JitterBuffer`].
pub fn receive_audio_packet<C: AudioCodec>(
    codec: &mut C,
    jitter: &mut JitterBuffer,
    raw: &[u8],
) -> Result<WireAudioHeader, &'static str> {
    let (header, encoded) = decode_audio_packet(raw)?;
    if header.codec != codec.codec_id() {
        return Err("Códec del paquete de audio no coincide con el receptor");
    }
    let frame = codec.decode(&encoded)?;
    jitter.push(header.seq, frame);
    Ok(header)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ImaAdpcmCodec;
    use codedesk_domain::{DeviceId, Permissions};

    fn make_session(audio: bool) -> Session {
        let local = DeviceId::parse("482917305").unwrap();
        let peer = DeviceId::parse("731204556").unwrap();
        let perms = Permissions {
            audio,
            ..Permissions::VIEW
        };
        let mut session = Session::request(&local, peer, perms).unwrap();
        session.authenticate().unwrap();
        session.accept(perms).unwrap();
        session
    }

    fn stereo_sine(seq: usize) -> AudioFrame {
        let mut pcm = Vec::with_capacity(960 * 2);
        for i in 0..960usize {
            let t = (seq * 960 + i) as f32 / 48_000.0;
            pcm.push(((t * 440.0 * std::f32::consts::TAU).sin() * 12_000.0) as i16);
            pcm.push(((t * 660.0 * std::f32::consts::TAU).sin() * 10_000.0) as i16);
        }
        AudioFrame {
            sample_rate: 48_000,
            channels: 2,
            pcm,
        }
    }

    #[test]
    fn adpcm_wire_packet_roundtrip_and_permission_enforcement() {
        let denied = make_session(false);
        let allowed = make_session(true);
        let mut enc = ImaAdpcmCodec::default();
        let mut dec = ImaAdpcmCodec::default();
        let mut jb = JitterBuffer::new(4);
        let frame = stereo_sine(0);

        assert!(encode_audio_packet(&denied, &mut enc, &frame, 1, 20).is_err());

        let wire = encode_audio_packet(&allowed, &mut enc, &frame, 7, 140).unwrap();
        assert_eq!(
            u16::from_le_bytes([wire[22], wire[23]]) as usize,
            wire.len() - AUDIO_HEADER_LEN
        );
        let hdr = receive_audio_packet(&mut dec, &mut jb, &wire).unwrap();
        assert_eq!(hdr.seq, 7);
        assert_eq!(hdr.timestamp_ms, 140);
        let out = jb.pop().unwrap();
        assert_eq!(out.pcm.len(), 960 * 2);

        // Rejects truncated and mismatched packets.
        assert!(decode_audio_packet(&wire[..10]).is_err());
        let mut bad_len = wire.clone();
        bad_len.push(0);
        assert!(decode_audio_packet(&bad_len).is_err());
    }

    #[cfg(feature = "opus")]
    #[test]
    fn opus_wire_packet_roundtrip_with_jitter_buffer() {
        use crate::{OpusCodec, OpusConfig};

        let allowed = make_session(true);
        let mut enc = OpusCodec::new(OpusConfig::desktop_stereo()).unwrap();
        let mut dec = OpusCodec::new(OpusConfig::desktop_stereo()).unwrap();
        let mut jb = JitterBuffer::new(2);

        for seq in 0..4u32 {
            let wire = encode_audio_packet(
                &allowed,
                &mut enc,
                &stereo_sine(seq as usize),
                seq,
                u64::from(seq) * 20,
            )
            .unwrap();
            let hdr = receive_audio_packet(&mut dec, &mut jb, &wire).unwrap();
            assert_eq!(hdr.codec, codedesk_protocol::WireAudioCodec::Opus);
            assert_eq!(hdr.seq, seq);
        }
        assert_eq!(jb.len(), 2);
        assert_eq!(jb.dropped_overflow, 2);
        assert_eq!(jb.pop().unwrap().pcm.len(), 960 * 2);

        // Cross-codec packet is rejected cleanly.
        let mut adpcm = ImaAdpcmCodec::default();
        let adpcm_wire =
            encode_audio_packet(&allowed, &mut adpcm, &stereo_sine(5), 10, 200).unwrap();
        assert!(receive_audio_packet(&mut dec, &mut jb, &adpcm_wire).is_err());
    }
}
