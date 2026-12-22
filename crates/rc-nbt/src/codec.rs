//! Binary NBT codec and Java Modified UTF-8.

use crate::error::{NbtError, Result};
use crate::tag::*;
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;
use std::io::{Cursor, Read, Write};

/// Maximum nesting depth accepted by the reader and writer.
///
/// 64 is far beyond any 1.8.9 chunk, level or player file (typically 5-12
/// levels) while keeping recursive decode/encode frames well inside small
/// worker-thread stacks.
pub(crate) const MAX_DEPTH: usize = 64;
const MAX_LIST_ELEMENTS: usize = 4 * 1024 * 1024;
const MAX_COMPOUND_ENTRIES: usize = 2 * 1024 * 1024;
const MAX_BYTE_ARRAY: usize = 64 * 1024 * 1024;
const MAX_INT_ARRAY: usize = 16 * 1024 * 1024;
const MAX_LONG_ARRAY: usize = 8 * 1024 * 1024;
/// Upper bound for a decompressed chunk or NBT stream, to stop zlib bombs.
const MAX_DECOMPRESSED_BYTES: u64 = 128 * 1024 * 1024;

fn invalid(message: impl Into<String>) -> NbtError {
    NbtError::Invalid(message.into())
}

fn read_exact_ctx<R: Read + ?Sized>(reader: &mut R, buf: &mut [u8], what: &str) -> Result<()> {
    reader.read_exact(buf).map_err(|err| {
        if err.kind() == std::io::ErrorKind::UnexpectedEof {
            invalid(format!("truncated input while reading {what}"))
        } else {
            NbtError::Io(err)
        }
    })
}

fn read_u8<R: Read + ?Sized>(reader: &mut R, what: &str) -> Result<u8> {
    let mut buf = [0u8; 1];
    read_exact_ctx(reader, &mut buf, what)?;
    Ok(buf[0])
}

fn read_i16<R: Read + ?Sized>(reader: &mut R, what: &str) -> Result<i16> {
    let mut buf = [0u8; 2];
    read_exact_ctx(reader, &mut buf, what)?;
    Ok(i16::from_be_bytes(buf))
}

fn read_u16<R: Read + ?Sized>(reader: &mut R, what: &str) -> Result<u16> {
    let mut buf = [0u8; 2];
    read_exact_ctx(reader, &mut buf, what)?;
    Ok(u16::from_be_bytes(buf))
}

fn read_i32<R: Read + ?Sized>(reader: &mut R, what: &str) -> Result<i32> {
    let mut buf = [0u8; 4];
    read_exact_ctx(reader, &mut buf, what)?;
    Ok(i32::from_be_bytes(buf))
}

fn read_i64<R: Read + ?Sized>(reader: &mut R, what: &str) -> Result<i64> {
    let mut buf = [0u8; 8];
    read_exact_ctx(reader, &mut buf, what)?;
    Ok(i64::from_be_bytes(buf))
}

fn read_f32<R: Read + ?Sized>(reader: &mut R, what: &str) -> Result<f32> {
    let mut buf = [0u8; 4];
    read_exact_ctx(reader, &mut buf, what)?;
    Ok(f32::from_be_bytes(buf))
}

fn read_f64<R: Read + ?Sized>(reader: &mut R, what: &str) -> Result<f64> {
    let mut buf = [0u8; 8];
    read_exact_ctx(reader, &mut buf, what)?;
    Ok(f64::from_be_bytes(buf))
}

fn read_checked_len<R: Read + ?Sized>(reader: &mut R, what: &str, max: usize) -> Result<usize> {
    let raw = read_i32(reader, what)?;
    if raw < 0 {
        return Err(invalid(format!("negative {what} length {raw}")));
    }
    let len = raw as usize;
    if len > max {
        return Err(invalid(format!(
            "{what} length {len} exceeds safety limit {max}"
        )));
    }
    Ok(len)
}

fn validate_tag_id(id: u8) -> Result<()> {
    if id > TAG_LONG_ARRAY {
        Err(invalid(format!("unknown tag type {id}")))
    } else {
        Ok(())
    }
}

fn write_tag_id<W: Write + ?Sized>(writer: &mut W, id: u8) -> Result<()> {
    writer.write_all(&[id])?;
    Ok(())
}

/// Encode a Rust string as Java Modified UTF-8.
///
/// U+0000 becomes `C0 80`; characters outside the BMP are written as two
/// three-byte surrogate code units. No four-byte sequences are produced.
pub(crate) fn encode_modified_utf8(input: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for unit in input.encode_utf16() {
        match unit {
            0x0001..=0x007f => out.push(unit as u8),
            0x0000 | 0x0080..=0x07ff => {
                out.push(0xc0 | ((unit >> 6) as u8 & 0x1f));
                out.push(0x80 | (unit as u8 & 0x3f));
            }
            _ => {
                out.push(0xe0 | ((unit >> 12) as u8 & 0x0f));
                out.push(0x80 | ((unit >> 6) as u8 & 0x3f));
                out.push(0x80 | (unit as u8 & 0x3f));
            }
        }
    }
    out
}

/// Decode Java Modified UTF-8.
///
/// Accepts canonical one-, two-, and three-byte sequences (including `C0 80`
/// for NUL and surrogate pairs for non-BMP characters). Bare NUL is accepted
/// on input because Java's `DataInputStream.readUTF` accepts it; four-byte
/// UTF-8 sequences, overlong forms other than `C0 80`, and unpaired surrogates
/// are rejected.
pub(crate) fn decode_modified_utf8(bytes: &[u8]) -> Result<String> {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let first = bytes[i];
        if first <= 0x7f {
            units.push(first as u16);
            i += 1;
            continue;
        }
        match first {
            0xc0..=0xdf => {
                if i + 1 >= bytes.len() {
                    return Err(invalid("truncated two-byte modified UTF-8 sequence"));
                }
                let second = bytes[i + 1];
                if second & 0xc0 != 0x80 {
                    return Err(invalid("invalid continuation byte in modified UTF-8"));
                }
                let value = (((first & 0x1f) as u16) << 6) | ((second & 0x3f) as u16);
                if value == 0 {
                    // Canonical encoding for NUL in Modified UTF-8.
                } else if value < 0x80 {
                    return Err(invalid("overlong two-byte modified UTF-8 sequence"));
                }
                units.push(value);
                i += 2;
            }
            0xe0..=0xef => {
                if i + 2 >= bytes.len() {
                    return Err(invalid("truncated three-byte modified UTF-8 sequence"));
                }
                let second = bytes[i + 1];
                let third = bytes[i + 2];
                if second & 0xc0 != 0x80 || third & 0xc0 != 0x80 {
                    return Err(invalid("invalid continuation byte in modified UTF-8"));
                }
                let value = (((first & 0x0f) as u16) << 12)
                    | (((second & 0x3f) as u16) << 6)
                    | ((third & 0x3f) as u16);
                if value < 0x0800 {
                    return Err(invalid("overlong three-byte modified UTF-8 sequence"));
                }
                units.push(value);
                i += 3;
            }
            _ => {
                return Err(invalid(format!(
                    "invalid modified UTF-8 lead byte 0x{first:02x}"
                )));
            }
        }
    }

    let mut out = String::with_capacity(units.len());
    let mut j = 0usize;
    while j < units.len() {
        let unit = units[j];
        if (0xd800..=0xdbff).contains(&unit) {
            if j + 1 >= units.len() {
                return Err(invalid("unpaired high surrogate in modified UTF-8"));
            }
            let low = units[j + 1];
            if !(0xdc00..=0xdfff).contains(&low) {
                return Err(invalid("unpaired high surrogate in modified UTF-8"));
            }
            let code_point = 0x10000 + (((unit as u32 - 0xd800) << 10) | (low as u32 - 0xdc00));
            let ch = char::from_u32(code_point)
                .ok_or_else(|| invalid("invalid surrogate pair in modified UTF-8"))?;
            out.push(ch);
            j += 2;
        } else if (0xdc00..=0xdfff).contains(&unit) {
            return Err(invalid("unpaired low surrogate in modified UTF-8"));
        } else {
            let ch = char::from_u32(unit as u32)
                .ok_or_else(|| invalid("invalid code unit in modified UTF-8"))?;
            out.push(ch);
            j += 1;
        }
    }
    Ok(out)
}

fn read_string<R: Read + ?Sized>(reader: &mut R, what: &str) -> Result<String> {
    let len = read_u16(reader, what)? as usize;
    let mut bytes = vec![0u8; len];
    read_exact_ctx(reader, &mut bytes, what)?;
    decode_modified_utf8(&bytes)
}

fn write_string<W: Write + ?Sized>(writer: &mut W, value: &str, what: &str) -> Result<()> {
    let encoded = encode_modified_utf8(value);
    let len = u16::try_from(encoded.len()).map_err(|_| {
        invalid(format!(
            "{what} encodes to {} bytes, exceeding the 65535-byte NBT string limit",
            encoded.len()
        ))
    })?;
    writer.write_all(&len.to_be_bytes())?;
    writer.write_all(&encoded)?;
    Ok(())
}

fn read_payload<R: Read + ?Sized>(reader: &mut R, tag_id: u8, depth: usize) -> Result<Tag> {
    if depth > MAX_DEPTH {
        return Err(invalid(format!(
            "NBT nesting depth exceeds the limit of {MAX_DEPTH}"
        )));
    }
    validate_tag_id(tag_id)?;
    match tag_id {
        TAG_END => Ok(Tag::End),
        TAG_BYTE => Ok(Tag::Byte(read_u8(reader, "byte tag")? as i8)),
        TAG_SHORT => Ok(Tag::Short(read_i16(reader, "short tag")?)),
        TAG_INT => Ok(Tag::Int(read_i32(reader, "int tag")?)),
        TAG_LONG => Ok(Tag::Long(read_i64(reader, "long tag")?)),
        TAG_FLOAT => Ok(Tag::Float(read_f32(reader, "float tag")?)),
        TAG_DOUBLE => Ok(Tag::Double(read_f64(reader, "double tag")?)),
        TAG_BYTE_ARRAY => {
            let len = read_checked_len(reader, "byte array", MAX_BYTE_ARRAY)?;
            let mut data = Vec::with_capacity(len.min(64 * 1024));
            let mut remaining = len;
            let mut chunk = [0u8; 16 * 1024];
            while remaining > 0 {
                let take = remaining.min(chunk.len());
                read_exact_ctx(reader, &mut chunk[..take], "byte array data")?;
                data.extend_from_slice(&chunk[..take]);
                remaining -= take;
            }
            Ok(Tag::ByteArray(data))
        }
        TAG_STRING => Ok(Tag::String(read_string(reader, "string tag")?)),
        TAG_LIST => {
            let element_id = read_u8(reader, "list element type")?;
            validate_tag_id(element_id)?;
            let len = read_checked_len(reader, "list", MAX_LIST_ELEMENTS)?;
            if element_id == TAG_END && len != 0 {
                return Err(invalid(
                    "list of TAG_End must have length 0, but declares elements",
                ));
            }
            let mut items = Vec::with_capacity(len.min(256));
            for _ in 0..len {
                items.push(read_payload(reader, element_id, depth + 1)?);
            }
            Ok(Tag::List(items))
        }
        TAG_COMPOUND => {
            let mut map = Compound::new();
            let mut count = 0usize;
            loop {
                let entry_id = read_u8(reader, "compound entry tag type")?;
                if entry_id == TAG_END {
                    break;
                }
                validate_tag_id(entry_id)?;
                count += 1;
                if count > MAX_COMPOUND_ENTRIES {
                    return Err(invalid(format!(
                        "compound has more than {MAX_COMPOUND_ENTRIES} entries"
                    )));
                }
                let name = read_string(reader, "compound entry name")?;
                let value = read_payload(reader, entry_id, depth + 1)?;
                map.insert(name, value);
            }
            Ok(Tag::Compound(map))
        }
        TAG_INT_ARRAY => {
            let len = read_checked_len(reader, "int array", MAX_INT_ARRAY)?;
            let mut data = Vec::with_capacity(len.min(4096));
            for _ in 0..len {
                data.push(read_i32(reader, "int array element")?);
            }
            Ok(Tag::IntArray(data))
        }
        TAG_LONG_ARRAY => {
            let len = read_checked_len(reader, "long array", MAX_LONG_ARRAY)?;
            let mut data = Vec::with_capacity(len.min(2048));
            for _ in 0..len {
                data.push(read_i64(reader, "long array element")?);
            }
            Ok(Tag::LongArray(data))
        }
        _ => Err(invalid(format!("unknown tag type {tag_id}"))),
    }
}

fn write_payload<W: Write + ?Sized>(writer: &mut W, tag: &Tag, depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(invalid(format!(
            "NBT nesting depth exceeds the limit of {MAX_DEPTH}"
        )));
    }
    match tag {
        Tag::End => {}
        Tag::Byte(value) => writer.write_all(&[*value as u8])?,
        Tag::Short(value) => writer.write_all(&value.to_be_bytes())?,
        Tag::Int(value) => writer.write_all(&value.to_be_bytes())?,
        Tag::Long(value) => writer.write_all(&value.to_be_bytes())?,
        Tag::Float(value) => writer.write_all(&value.to_be_bytes())?,
        Tag::Double(value) => writer.write_all(&value.to_be_bytes())?,
        Tag::ByteArray(data) => {
            if data.len() > MAX_BYTE_ARRAY {
                return Err(invalid(format!(
                    "byte array length {} exceeds safety limit {MAX_BYTE_ARRAY}",
                    data.len()
                )));
            }
            let len = i32::try_from(data.len()).map_err(|_| invalid("byte array too long"))?;
            writer.write_all(&len.to_be_bytes())?;
            writer.write_all(data)?;
        }
        Tag::String(value) => write_string(writer, value, "string tag")?,
        Tag::List(items) => {
            if items.len() > MAX_LIST_ELEMENTS {
                return Err(invalid(format!(
                    "list length {} exceeds safety limit {MAX_LIST_ELEMENTS}",
                    items.len()
                )));
            }
            let element_id = items.first().map(Tag::id).unwrap_or(TAG_END);
            if element_id == TAG_END && !items.is_empty() {
                return Err(invalid("list contains TAG_End elements"));
            }
            if items.iter().any(|item| item.id() != element_id) {
                return Err(invalid("list contains elements of different tag types"));
            }
            let len = i32::try_from(items.len()).map_err(|_| invalid("list too long"))?;
            writer.write_all(&[element_id])?;
            writer.write_all(&len.to_be_bytes())?;
            for item in items {
                write_payload(writer, item, depth + 1)?;
            }
        }
        Tag::Compound(map) => {
            if map.len() > MAX_COMPOUND_ENTRIES {
                return Err(invalid(format!(
                    "compound has {} entries, exceeding safety limit {MAX_COMPOUND_ENTRIES}",
                    map.len()
                )));
            }
            for (name, value) in map {
                if value.id() == TAG_END {
                    return Err(invalid(format!(
                        "compound entry {name:?} has TAG_End as a value"
                    )));
                }
                validate_tag_id(value.id())?;
                writer.write_all(&[value.id()])?;
                write_string(writer, name, "compound entry name")?;
                write_payload(writer, value, depth + 1)?;
            }
            writer.write_all(&[TAG_END])?;
        }
        Tag::IntArray(data) => {
            if data.len() > MAX_INT_ARRAY {
                return Err(invalid(format!(
                    "int array length {} exceeds safety limit {MAX_INT_ARRAY}",
                    data.len()
                )));
            }
            let len = i32::try_from(data.len()).map_err(|_| invalid("int array too long"))?;
            writer.write_all(&len.to_be_bytes())?;
            for value in data {
                writer.write_all(&value.to_be_bytes())?;
            }
        }
        Tag::LongArray(data) => {
            if data.len() > MAX_LONG_ARRAY {
                return Err(invalid(format!(
                    "long array length {} exceeds safety limit {MAX_LONG_ARRAY}",
                    data.len()
                )));
            }
            let len = i32::try_from(data.len()).map_err(|_| invalid("long array too long"))?;
            writer.write_all(&len.to_be_bytes())?;
            for value in data {
                writer.write_all(&value.to_be_bytes())?;
            }
        }
    }
    Ok(())
}

/// Read a named root tag from uncompressed NBT data.
///
/// A leading `TAG_End` is returned as `("", Tag::End)`, matching how Java's
/// reader treats an empty stream root.
pub fn read_named<R: Read>(reader: &mut R) -> Result<(String, Tag)> {
    let tag_id = read_u8(reader, "root tag type")?;
    if tag_id == TAG_END {
        return Ok((String::new(), Tag::End));
    }
    validate_tag_id(tag_id)?;
    let name = read_string(reader, "root name")?;
    let tag = read_payload(reader, tag_id, 0)?;
    Ok((name, tag))
}

/// Write a named root tag as uncompressed NBT data.
pub fn write_named<W: Write>(writer: &mut W, name: &str, tag: &Tag) -> Result<()> {
    if matches!(tag, Tag::End) {
        return write_tag_id(writer, TAG_END);
    }
    validate_tag_id(tag.id())?;
    write_tag_id(writer, tag.id())?;
    write_string(writer, name, "root name")?;
    write_payload(writer, tag, 0)?;
    Ok(())
}

/// Read the unnamed network-NBT root used by protocol 47 item stacks.
pub fn read_network<R: Read>(reader: &mut R) -> Result<Tag> {
    let tag_id = read_u8(reader, "network root tag type")?;
    if tag_id == TAG_END {
        return Ok(Tag::End);
    }
    read_payload(reader, tag_id, 0)
}

/// Write the unnamed network-NBT root used by protocol 47 item stacks.
pub fn write_network<W: Write>(writer: &mut W, tag: &Tag) -> Result<()> {
    write_tag_id(writer, tag.id())?;
    if !matches!(tag, Tag::End) {
        write_payload(writer, tag, 0)?;
    }
    Ok(())
}

/// Parse an unnamed-root network NBT value and reject trailing bytes.
pub fn from_bytes(bytes: &[u8]) -> Result<Tag> {
    let mut cursor = Cursor::new(bytes);
    let tag = read_network(&mut cursor)?;
    if cursor.position() as usize != bytes.len() {
        return Err(invalid(format!(
            "trailing data after NBT root ({} unread bytes)",
            bytes.len() - cursor.position() as usize
        )));
    }
    Ok(tag)
}

/// Encode an unnamed-root network NBT value.
pub fn to_bytes(tag: &Tag) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    write_network(&mut out, tag)?;
    Ok(out)
}

/// Read a gzip-compressed named root.
///
/// The complete gzip stream is decoded to EOF so the trailer/CRC is verified,
/// then the NBT root is parsed and trailing bytes are rejected.
pub fn read_gzip<R: Read>(reader: &mut R) -> Result<(String, Tag)> {
    let mut decoder = GzDecoder::new(reader);
    let bytes = read_limited_stream(&mut decoder, "gzip", None)?;
    parse_named_exact(&bytes)
}

/// Write a gzip-compressed named root.
pub fn write_gzip<W: Write>(writer: &mut W, name: &str, tag: &Tag) -> Result<()> {
    let mut encoder = GzEncoder::new(writer, Compression::default());
    write_named(&mut encoder, name, tag)?;
    let inner = encoder.finish()?;
    inner.flush()?;
    Ok(())
}

/// Read a zlib-compressed named root.
///
/// The complete zlib stream is decoded to EOF so the checksum is verified,
/// then the NBT root is parsed and trailing bytes are rejected.
pub fn read_zlib<R: Read>(reader: &mut R) -> Result<(String, Tag)> {
    let mut decoder = ZlibDecoder::new(reader);
    let bytes = read_limited_stream(&mut decoder, "zlib", None)?;
    parse_named_exact(&bytes)
}

/// Write a zlib-compressed named root.
pub fn write_zlib<W: Write>(writer: &mut W, name: &str, tag: &Tag) -> Result<()> {
    let mut encoder = ZlibEncoder::new(writer, Compression::default());
    write_named(&mut encoder, name, tag)?;
    let inner = encoder.finish()?;
    inner.flush()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Crate-internal helpers used by RegionFile
// ---------------------------------------------------------------------------

/// Serialize a named root with an empty root name (the format stored in `.mca`
/// chunks).
pub(crate) fn encode_named_chunk(tag: &Tag) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    write_named(&mut out, "", tag)?;
    Ok(out)
}

/// Parse a named-root payload and reject trailing bytes.
pub(crate) fn parse_named_exact(bytes: &[u8]) -> Result<(String, Tag)> {
    let mut cursor = Cursor::new(bytes);
    let (name, tag) = read_named(&mut cursor)?;
    if cursor.position() as usize != bytes.len() {
        return Err(invalid(format!(
            "trailing data after chunk NBT ({} unread bytes)",
            bytes.len() - cursor.position() as usize
        )));
    }
    Ok((name, tag))
}

/// Compress bytes with zlib at the default level.
pub(crate) fn compress_zlib(data: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

/// Read a decompressor to EOF with a hard output limit.
fn read_limited_stream<R: Read>(
    reader: &mut R,
    label: &str,
    max_bytes: Option<u64>,
) -> Result<Vec<u8>> {
    let limit = max_bytes.unwrap_or(MAX_DECOMPRESSED_BYTES);
    let mut out = Vec::new();
    let mut limited = reader.take(limit + 1);
    limited
        .read_to_end(&mut out)
        .map_err(|err| invalid(format!("corrupt {label} stream: {err}")))?;
    if out.len() as u64 > limit {
        return Err(invalid(format!(
            "{label} stream decompresses beyond {limit} bytes"
        )));
    }
    Ok(out)
}

/// Decompress a chunk payload according to its protocol-47 compression id.
pub(crate) fn decompress_chunk(codec: u8, data: &[u8]) -> Result<Vec<u8>> {
    let out = match codec {
        crate::region::COMPRESSION_GZIP => {
            let mut decoder = GzDecoder::new(data);
            read_limited_stream(&mut decoder, "gzip chunk", None)?
        }
        crate::region::COMPRESSION_ZLIB => {
            let mut decoder = ZlibDecoder::new(data);
            read_limited_stream(&mut decoder, "zlib chunk", None)?
        }
        crate::region::COMPRESSION_NONE => {
            if data.len() as u64 > MAX_DECOMPRESSED_BYTES {
                return Err(invalid(format!(
                    "uncompressed chunk exceeds {MAX_DECOMPRESSED_BYTES} bytes"
                )));
            }
            data.to_vec()
        }
        other => {
            return Err(invalid(format!(
                "unsupported chunk compression type {other}"
            )));
        }
    };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modified_utf8_golden_encodings() {
        assert_eq!(encode_modified_utf8("hello"), b"hello");
        assert_eq!(encode_modified_utf8("\0"), [0xc0, 0x80]);
        assert_eq!(encode_modified_utf8("é"), [0xc3, 0xa9]);
        assert_eq!(encode_modified_utf8("€"), [0xe2, 0x82, 0xac]);
        // U+1F600 is UTF-16 D83D DE00: two three-byte surrogate units.
        assert_eq!(
            encode_modified_utf8("😀"),
            [0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]
        );
        assert_eq!(
            encode_modified_utf8("a\0é€😀z").len(),
            1 + 2 + 2 + 3 + 6 + 1
        );
    }

    #[test]
    fn modified_utf8_round_trips_unicode() {
        for text in [
            "",
            "plain ASCII",
            "nul \0 inside \0 twice",
            "café naïve résumé",
            "€100 — “quotes”",
            "😀🎮🧱🚀",
            "mixed \0 é € 😀 \u{10FFFF}",
        ] {
            let encoded = encode_modified_utf8(text);
            assert!(
                !encoded.iter().any(|&b| b >= 0xf0),
                "Modified UTF-8 must not contain 4-byte lead bytes"
            );
            assert_eq!(decode_modified_utf8(&encoded).unwrap(), text);
        }
    }

    #[test]
    fn modified_utf8_accepts_bare_nul_but_rejects_invalid_sequences() {
        assert_eq!(decode_modified_utf8(&[0x00, b'a']).unwrap(), "\0a");
        // Standard UTF-8 four-byte emoji is not Modified UTF-8.
        assert!(decode_modified_utf8(&[0xf0, 0x9f, 0x98, 0x80]).is_err());
        // Truncated sequences and bad continuation bytes.
        assert!(decode_modified_utf8(&[0xc0]).is_err());
        assert!(decode_modified_utf8(&[0xc0, 0x00]).is_err());
        assert!(decode_modified_utf8(&[0xe2, 0x82]).is_err());
        assert!(decode_modified_utf8(&[0xe2, 0x00, 0xac]).is_err());
        // Overlong non-NUL two- and three-byte forms.
        assert!(decode_modified_utf8(&[0xc1, 0x81]).is_err());
        assert!(decode_modified_utf8(&[0xe0, 0x80, 0x80]).is_err());
        // Lone surrogates.
        assert!(decode_modified_utf8(&[0xed, 0xa0, 0xbd]).is_err());
        assert!(decode_modified_utf8(&[0xed, 0xb8, 0x80]).is_err());
        assert!(decode_modified_utf8(&[0xed, 0xa0, 0xbd, b'a']).is_err());
    }

    #[test]
    fn string_length_limit_is_enforced() {
        // 21846 three-byte units is 65538 encoded bytes for a BMP char.
        let too_long = "€".repeat(21_846);
        let mut out = Vec::new();
        let err = write_named(&mut out, "", &Tag::String(too_long)).unwrap_err();
        assert!(matches!(err, NbtError::Invalid(_)));
        // Exactly 21845 characters fit in 65535 bytes.
        let fits = "€".repeat(21_845);
        let mut out = Vec::new();
        write_named(&mut out, "", &Tag::String(fits.clone())).unwrap();
        let mut cur = Cursor::new(out);
        let (_, tag) = read_named(&mut cur).unwrap();
        assert_eq!(tag, Tag::String(fits));
    }

    #[test]
    fn empty_root_is_end() {
        assert_eq!(
            read_named(&mut Cursor::new([0u8])).unwrap(),
            (String::new(), Tag::End)
        );
        assert_eq!(read_network(&mut Cursor::new([0u8])).unwrap(), Tag::End);
        let mut out = Vec::new();
        write_named(&mut out, "ignored", &Tag::End).unwrap();
        assert_eq!(out, [0]);
        let mut out = Vec::new();
        write_network(&mut out, &Tag::End).unwrap();
        assert_eq!(out, [0]);
    }
}
