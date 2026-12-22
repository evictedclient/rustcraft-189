//! Length-prefixed frame construction, compression and raw packet payloads.

use crate::codec::{Reader, Writer, MAX_PACKET_SIZE};
use crate::error::{ProtoError, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::{Read, Write};

/// Vanilla's default compression threshold (`network-compression-threshold`).
pub const DEFAULT_COMPRESSION_THRESHOLD: i32 = 256;
/// A frame body may hold a maximum packet plus modest zlib overhead.
pub const MAX_FRAME_SIZE: usize = MAX_PACKET_SIZE + 1024;

/// A decoded packet id and payload bytes (without the id VarInt).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawPacket {
    pub id: i32,
    pub data: Vec<u8>,
}

impl RawPacket {
    pub fn new(id: i32, data: Vec<u8>) -> Self {
        Self { id, data }
    }

    /// Encode the packet id followed by the payload (no length prefix).
    pub fn to_payload(&self) -> Result<Vec<u8>> {
        encode_packet_payload(self.id, &self.data)
    }

    /// Decode packet id plus payload from a slice.
    pub fn from_payload(payload: &[u8]) -> Result<Self> {
        decode_packet_payload(payload)
    }
}

/// Encode packet id + data, enforcing the 2 MiB payload limit.
pub fn encode_packet_payload(id: i32, data: &[u8]) -> Result<Vec<u8>> {
    let mut w = Writer::with_capacity(data.len() + 5);
    w.write_varint(id)?;
    w.write_bytes(data)?;
    let bytes = w.into_inner();
    if bytes.len() > MAX_PACKET_SIZE {
        return Err(ProtoError::PacketTooLarge {
            len: bytes.len(),
            max: MAX_PACKET_SIZE,
        });
    }
    Ok(bytes)
}

/// Decode packet id + data from a payload slice.
pub fn decode_packet_payload(payload: &[u8]) -> Result<RawPacket> {
    if payload.len() > MAX_PACKET_SIZE {
        return Err(ProtoError::PacketTooLarge {
            len: payload.len(),
            max: MAX_PACKET_SIZE,
        });
    }
    if payload.is_empty() {
        return Err(ProtoError::InvalidPacket("empty packet payload".into()));
    }
    let mut r = Reader::new(payload);
    let id = r.read_varint()?;
    let data = r.read_rest();
    Ok(RawPacket { id, data })
}

fn zlib_compress(input: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(input)
        .map_err(|e| ProtoError::Compression(e.to_string()))?;
    encoder
        .finish()
        .map_err(|e| ProtoError::Compression(e.to_string()))
}

fn zlib_decompress(input: &[u8], expected: usize) -> Result<Vec<u8>> {
    if expected > MAX_PACKET_SIZE {
        return Err(ProtoError::PacketTooLarge {
            len: expected,
            max: MAX_PACKET_SIZE,
        });
    }
    let decoder = ZlibDecoder::new(input);
    let mut limited = decoder.take(expected as u64 + 1);
    let mut out = Vec::with_capacity(expected.min(64 * 1024));
    limited
        .read_to_end(&mut out)
        .map_err(|e| ProtoError::Compression(e.to_string()))?;
    if out.len() != expected {
        return Err(ProtoError::DecompressedSizeMismatch {
            declared: expected,
            actual: out.len(),
        });
    }
    Ok(out)
}

/// Apply the 1.8.9 compression stage to a packet payload (`id + data`).
///
/// The returned bytes are the frame body after the outer frame-length VarInt:
/// either `[dataLength=0][payload]` or `[dataLength][zlib(payload)]`.
pub fn compress_payload(payload: &[u8], threshold: Option<usize>) -> Result<Vec<u8>> {
    let Some(threshold) = threshold else {
        return Ok(payload.to_vec());
    };
    let mut w = Writer::new();
    if payload.len() >= threshold {
        let compressed = zlib_compress(payload)?;
        w.write_varint(payload.len() as i32)?;
        w.write_bytes(&compressed)?;
    } else {
        w.write_varint(0)?;
        w.write_bytes(payload)?;
    }
    if w.len() > MAX_FRAME_SIZE {
        return Err(ProtoError::FrameTooLarge {
            len: w.len(),
            max: MAX_FRAME_SIZE,
        });
    }
    Ok(w.into_inner())
}

/// Reverse [`compress_payload`], returning the uncompressed `id + data`.
pub fn decompress_payload(body: &[u8], threshold: Option<usize>) -> Result<Vec<u8>> {
    if body.len() > MAX_FRAME_SIZE {
        return Err(ProtoError::FrameTooLarge {
            len: body.len(),
            max: MAX_FRAME_SIZE,
        });
    }
    let Some(_threshold) = threshold else {
        if body.len() > MAX_PACKET_SIZE {
            return Err(ProtoError::PacketTooLarge {
                len: body.len(),
                max: MAX_PACKET_SIZE,
            });
        }
        return Ok(body.to_vec());
    };
    let mut r = Reader::new(body);
    let data_length = r.read_varint()?;
    if data_length < 0 {
        return Err(ProtoError::NegativeLength {
            context: "compressed data length",
            len: data_length as i64,
        });
    }
    let data_length = data_length as usize;
    if data_length > MAX_PACKET_SIZE {
        return Err(ProtoError::PacketTooLarge {
            len: data_length,
            max: MAX_PACKET_SIZE,
        });
    }
    let compressed = r.read_rest();
    if data_length == 0 {
        // Uncompressed payload. Tolerate peers that compress below threshold.
        if compressed.len() > MAX_PACKET_SIZE {
            return Err(ProtoError::PacketTooLarge {
                len: compressed.len(),
                max: MAX_PACKET_SIZE,
            });
        }
        Ok(compressed)
    } else {
        zlib_decompress(&compressed, data_length)
    }
}

/// Build a complete uncompressed-on-the-wire frame: length VarInt + body.
///
/// Encryption is applied later to these bytes as a continuous stream,
/// including the length prefix.
pub fn build_frame(id: i32, data: &[u8], threshold: Option<usize>) -> Result<Vec<u8>> {
    let payload = encode_packet_payload(id, data)?;
    let inner = compress_payload(&payload, threshold)?;
    let mut out = Writer::with_capacity(inner.len() + 5);
    out.write_varint(inner.len() as i32)?;
    out.write_bytes(&inner)?;
    Ok(out.into_inner())
}

/// Parse a frame body (after the frame-length VarInt) into a raw packet.
pub fn parse_frame_body(body: &[u8], threshold: Option<usize>) -> Result<RawPacket> {
    if body.len() > MAX_FRAME_SIZE {
        return Err(ProtoError::FrameTooLarge {
            len: body.len(),
            max: MAX_FRAME_SIZE,
        });
    }
    let payload = decompress_payload(body, threshold)?;
    decode_packet_payload(&payload)
}

/// Decode one complete frame from the start of `bytes`.
/// Returns the packet and the number of bytes consumed.
pub fn decode_frame(bytes: &[u8], threshold: Option<usize>) -> Result<(RawPacket, usize)> {
    let mut r = Reader::new(bytes);
    let frame_len = r.read_varint()?;
    if frame_len < 0 {
        return Err(ProtoError::NegativeLength {
            context: "frame length",
            len: frame_len as i64,
        });
    }
    let frame_len = frame_len as usize;
    if frame_len > MAX_FRAME_SIZE {
        return Err(ProtoError::FrameTooLarge {
            len: frame_len,
            max: MAX_FRAME_SIZE,
        });
    }
    let body = r.read_exact(frame_len)?;
    let packet = parse_frame_body(body, threshold)?;
    Ok((packet, r.position()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncompressed_frame_layout() {
        let frame = build_frame(0x00, &[0x01, 0x02, 0x03], None).unwrap();
        assert_eq!(frame, vec![0x04, 0x00, 0x01, 0x02, 0x03]);
        let (packet, used) = decode_frame(&frame, None).unwrap();
        assert_eq!(used, frame.len());
        assert_eq!(packet, RawPacket::new(0x00, vec![0x01, 0x02, 0x03]));
    }

    #[test]
    fn below_threshold_is_sent_uncompressed_inside_compressed_format() {
        let threshold = Some(256);
        let data = vec![7u8; 10];
        let frame = build_frame(0x03, &data, threshold).unwrap();
        // outer len, dataLength=0, id=3, data...
        // body = 1 (dataLength) + 1 (id) + 10 (data) = 12
        assert_eq!(frame[0], 12);
        assert_eq!(frame[1], 0);
        assert_eq!(frame[2], 0x03);
        assert_eq!(frame.len(), 13);
        let (packet, _) = decode_frame(&frame, threshold).unwrap();
        assert_eq!(packet, RawPacket::new(0x03, data));
    }

    #[test]
    fn above_threshold_is_zlib_compressed() {
        let threshold = Some(64);
        let data = vec![b'A'; 4096];
        let frame = build_frame(0x02, &data, threshold).unwrap();
        assert!(frame.len() < 200, "frame was {} bytes", frame.len());
        let (packet, used) = decode_frame(&frame, threshold).unwrap();
        assert_eq!(used, frame.len());
        assert_eq!(packet, RawPacket::new(0x02, data));
    }

    #[test]
    fn threshold_zero_compresses_all_packets() {
        let threshold = Some(0);
        let frame = build_frame(0x00, &[], threshold).unwrap();
        let mut r = Reader::new(&frame);
        let _outer = r.read_varint().unwrap();
        let data_length = r.read_varint().unwrap();
        assert_eq!(data_length, 1);
        let (packet, _) = decode_frame(&frame, threshold).unwrap();
        assert_eq!(packet, RawPacket::new(0x00, vec![]));
    }

    #[test]
    fn rejects_oversized_and_mismatched_frames() {
        let big = vec![0u8; MAX_PACKET_SIZE + 1];
        assert!(matches!(
            encode_packet_payload(0, &big),
            Err(ProtoError::PacketTooLarge { .. })
        ));

        // Declared uncompressed size 5, but the zlib stream holds 3 bytes.
        let compressed = zlib_compress(&[0, 1, 2]).unwrap();
        let mut w = Writer::new();
        w.write_varint(5).unwrap();
        w.write_bytes(&compressed).unwrap();
        assert!(matches!(
            decompress_payload(w.as_slice(), Some(256)),
            Err(ProtoError::DecompressedSizeMismatch {
                declared: 5,
                actual: 3
            })
        ));

        // Invalid zlib data is reported as a compression error.
        let mut bad = Writer::new();
        bad.write_varint(3).unwrap();
        bad.write_bytes(&[0, 1, 2]).unwrap();
        assert!(matches!(
            decompress_payload(bad.as_slice(), Some(256)),
            Err(ProtoError::Compression(_))
        ));
    }

    #[test]
    fn multiple_frames_decode_sequentially() {
        let mut stream = build_frame(0x00, &[1, 2], None).unwrap();
        let second = build_frame(0x01, b"hello", None).unwrap();
        let first_len = stream.len();
        stream.extend_from_slice(&second);
        let (p1, n1) = decode_frame(&stream, None).unwrap();
        let (p2, n2) = decode_frame(&stream[n1..], None).unwrap();
        assert_eq!(n1, first_len);
        assert_eq!(p1, RawPacket::new(0x00, vec![1, 2]));
        assert_eq!(p2, RawPacket::new(0x01, b"hello".to_vec()));
        assert_eq!(n1 + n2, stream.len());
    }
}
