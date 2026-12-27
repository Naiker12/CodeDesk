// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use codedesk_domain::{Frame, VideoDecoder};
use codedesk_infra_codec::{CodecConfig, H264Decoder};
#[cfg(windows)]
fn main() -> Result<(), String> {
    use codedesk_infra_codec::media_foundation::{MfEncoder, hardware_encoders};
    println!("Hardware H.264: {:?}", hardware_encoders()?);
    let mut encoder = MfEncoder::new(CodecConfig::default())?;
    let mut decoder = H264Decoder::new()?;
    for sequence in 0..5 {
        let frame = Frame {
            width: 640,
            height: 360,
            rgba: [240, 30, 30, 255].repeat(640 * 360),
        };
        let packet = encoder.encode(&frame, sequence * 33)?.ok_or("No packet")?;
        let decoded = decoder.decode(&packet, vec![])?.ok_or("No decoded frame")?;
        println!(
            "{} bytes, IDR={}, decoded={}x{}, encode={:.2}ms, backend={}",
            packet.bytes.len(),
            packet.keyframe,
            decoded.width,
            decoded.height,
            encoder.encode_ms,
            encoder.backend_name
        );
    }
    Ok(())
}
#[cfg(not(windows))]
fn main() {
    println!("Requires Windows");
}
