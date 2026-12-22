//! Protocol 47 primitive and composite codecs.

use crate::error::{ProtoError, Result};
use rc_core::BlockPos;
use uuid::Uuid;

/// Maximum Java string length accepted by the vanilla 1.8.9 packet codec.
pub const MAX_STRING_CHARS: usize = 32_767;
/// Worst-case UTF-8 size of a maximum-length string (4 bytes per code point).
pub const MAX_STRING_BYTES: usize = MAX_STRING_CHARS * 4;
/// Vanilla's 1.8.9 compressed packet limit is 2 MiB.
pub const MAX_PACKET_SIZE: usize = 2 * 1024 * 1024;
/// Upper bound for any single array or byte-array length field.
pub const MAX_ARRAY_LEN: usize = 2 * 1024 * 1024;
/// Matches `rc-nbt`'s nesting limit. The skipper is recursive, so a small
/// limit keeps hostile nested NBT far away from thread stack limits.
const MAX_NBT_DEPTH: usize = 64;

/// Borrowed cursor over a packet payload.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    #[inline]
    pub fn position(&self) -> usize {
        self.pos
    }

    #[inline]
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.pos == self.data.len()
    }

    /// Fail if unconsumed bytes remain. Used by typed packet decoders.
    pub fn finish(&self) -> Result<()> {
        if self.remaining() == 0 {
            Ok(())
        } else {
            Err(ProtoError::TrailingBytes {
                remaining: self.remaining(),
            })
        }
    }

    #[inline]
    pub fn read_exact(&mut self, len: usize) -> Result<&'a [u8]> {
        let remaining = self.remaining();
        if len > remaining {
            return Err(ProtoError::UnexpectedEof {
                needed: len,
                remaining,
            });
        }
        let slice = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(slice)
    }

    #[inline]
    pub fn read_u8(&mut self) -> Result<u8> {
        Ok(self.read_exact(1)?[0])
    }

    #[inline]
    pub fn read_i8(&mut self) -> Result<i8> {
        Ok(self.read_u8()? as i8)
    }

    #[inline]
    pub fn read_bool(&mut self) -> Result<bool> {
        Ok(self.read_u8()? != 0)
    }

    #[inline]
    pub fn read_u16(&mut self) -> Result<u16> {
        let bytes: [u8; 2] = self.read_exact(2)?.try_into().unwrap();
        Ok(u16::from_be_bytes(bytes))
    }

    #[inline]
    pub fn read_i16(&mut self) -> Result<i16> {
        let bytes: [u8; 2] = self.read_exact(2)?.try_into().unwrap();
        Ok(i16::from_be_bytes(bytes))
    }

    #[inline]
    pub fn read_i32(&mut self) -> Result<i32> {
        let bytes: [u8; 4] = self.read_exact(4)?.try_into().unwrap();
        Ok(i32::from_be_bytes(bytes))
    }

    #[inline]
    pub fn read_i64(&mut self) -> Result<i64> {
        let bytes: [u8; 8] = self.read_exact(8)?.try_into().unwrap();
        Ok(i64::from_be_bytes(bytes))
    }

    #[inline]
    pub fn read_f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.read_i32()? as u32))
    }

    #[inline]
    pub fn read_f64(&mut self) -> Result<f64> {
        Ok(f64::from_bits(self.read_i64()? as u64))
    }

    /// Decode a 32-bit VarInt. At most 5 bytes are accepted.
    pub fn read_varint(&mut self) -> Result<i32> {
        let mut result: u32 = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.read_u8()?;
            result |= ((byte & 0x7f) as u32) << shift;
            if byte & 0x80 == 0 {
                return Ok(result as i32);
            }
        }
        Err(ProtoError::VarIntTooLong)
    }

    /// Decode a 64-bit VarLong. At most 10 bytes are accepted.
    pub fn read_varlong(&mut self) -> Result<i64> {
        let mut result: u64 = 0;
        for shift in (0..70).step_by(7) {
            let byte = self.read_u8()?;
            result |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Ok(result as i64);
            }
        }
        Err(ProtoError::VarLongTooLong)
    }

    /// Decode a VarInt-prefixed UTF-8 string, enforcing the vanilla character limit.
    pub fn read_string(&mut self) -> Result<String> {
        let len = self.read_varint()?;
        if len < 0 {
            return Err(ProtoError::NegativeLength {
                context: "string",
                len: len as i64,
            });
        }
        let len = len as usize;
        if len > MAX_STRING_BYTES {
            return Err(ProtoError::LengthLimit {
                context: "string",
                len,
                limit: MAX_STRING_BYTES,
            });
        }
        let bytes = self.read_exact(len)?;
        let s = std::str::from_utf8(bytes)
            .map_err(|e| ProtoError::InvalidUtf8(e.to_string()))?
            .to_owned();
        let chars = s.chars().count();
        if chars > MAX_STRING_CHARS {
            return Err(ProtoError::StringTooLong {
                chars,
                max: MAX_STRING_CHARS,
            });
        }
        Ok(s)
    }

    /// Decode a non-negative VarInt length used for an array or byte array.
    pub fn read_len_varint(&mut self, context: &'static str) -> Result<usize> {
        let len = self.read_varint()?;
        length_from_i64(context, len as i64)
    }

    pub fn read_len_i16(&mut self, context: &'static str) -> Result<usize> {
        let len = self.read_i16()?;
        length_from_i64(context, len as i64)
    }

    pub fn read_len_i32(&mut self, context: &'static str) -> Result<usize> {
        let len = self.read_i32()?;
        length_from_i64(context, len as i64)
    }

    /// Decode a VarInt-length-prefixed byte array.
    pub fn read_byte_array_varint(&mut self, context: &'static str) -> Result<Vec<u8>> {
        let len = self.read_len_varint(context)?;
        Ok(self.read_exact(len)?.to_vec())
    }

    /// Read all remaining bytes and advance to the end.
    pub fn read_rest(&mut self) -> Vec<u8> {
        let out = self.data[self.pos..].to_vec();
        self.pos = self.data.len();
        out
    }

    /// 128-bit UUID: two big-endian signed longs.
    pub fn read_uuid(&mut self) -> Result<Uuid> {
        let bytes: [u8; 16] = self.read_exact(16)?.try_into().unwrap();
        Ok(Uuid::from_bytes(bytes))
    }

    pub fn read_position(&mut self) -> Result<BlockPos> {
        Ok(BlockPos::from_protocol_position(self.read_i64()?))
    }

    pub fn read_vec3i16(&mut self) -> Result<Vec3i16> {
        Ok(Vec3i16 {
            x: self.read_i16()?,
            y: self.read_i16()?,
            z: self.read_i16()?,
        })
    }

    /// Item stack: item id (-1 means empty), then count, damage and optional
    /// raw network NBT.
    pub fn read_slot(&mut self) -> Result<Slot> {
        let item_id = self.read_i16()?;
        if item_id < 0 {
            return Ok(Slot {
                item_id: -1,
                ..Slot::default()
            });
        }
        let count = self.read_i8()?;
        let damage = self.read_i16()?;
        let nbt = self.read_optional_nbt()?;
        Ok(Slot {
            item_id,
            count,
            damage,
            nbt,
        })
    }

    /// Read a non-optional network NBT root. The returned bytes include the
    /// root tag type byte, root name and payload, exactly as they appear on
    /// the wire. Keeping raw bytes avoids an NBT dependency in this crate.
    pub fn read_nbt(&mut self) -> Result<Vec<u8>> {
        let tag_type = self.read_u8()?;
        if tag_type == 0 {
            return Err(ProtoError::InvalidNbt(
                "unexpected TAG_End where a root tag was required".into(),
            ));
        }
        let mut out = Vec::with_capacity(16);
        out.push(tag_type);
        self.copy_nbt_root(&mut out, tag_type)?;
        Ok(out)
    }

    /// Protocol 47 optional NBT: a single zero byte means absent; otherwise a
    /// network NBT root follows.
    pub fn read_optional_nbt(&mut self) -> Result<Option<Vec<u8>>> {
        let tag_type = self.read_u8()?;
        if tag_type == 0 {
            return Ok(None);
        }
        let mut out = Vec::with_capacity(16);
        out.push(tag_type);
        self.copy_nbt_root(&mut out, tag_type)?;
        Ok(Some(out))
    }

    /// Copy the root tag's name (unsigned 16-bit length + Modified UTF-8 bytes)
    /// and payload. The root name is normally empty in 1.8.9, but the length
    /// field is still on the wire and must be consumed.
    fn copy_nbt_root(&mut self, out: &mut Vec<u8>, tag_type: u8) -> Result<()> {
        if tag_type == 0 || tag_type > 12 {
            return Err(ProtoError::InvalidNbt(format!(
                "invalid root NBT tag type {tag_type}"
            )));
        }
        let name_len_bytes = self.read_exact(2)?;
        let name_len = u16::from_be_bytes(name_len_bytes.try_into().unwrap()) as usize;
        out.extend_from_slice(name_len_bytes);
        self.copy_raw(name_len, out)?;
        self.copy_nbt_payload(tag_type, out, 0)
    }

    fn copy_raw(&mut self, len: usize, out: &mut Vec<u8>) -> Result<()> {
        if out.len().saturating_add(len) > MAX_PACKET_SIZE {
            return Err(ProtoError::LengthLimit {
                context: "NBT",
                len: out.len().saturating_add(len),
                limit: MAX_PACKET_SIZE,
            });
        }
        let bytes = self.read_exact(len)?;
        out.extend_from_slice(bytes);
        Ok(())
    }

    /// Copy the root name and payload of an already-read tag type byte.
    fn copy_nbt_payload(&mut self, tag_type: u8, out: &mut Vec<u8>, depth: usize) -> Result<()> {
        if depth > MAX_NBT_DEPTH {
            return Err(ProtoError::InvalidNbt("NBT nesting is too deep".into()));
        }
        match tag_type {
            1 => self.copy_raw(1, out), // TAG_Byte
            2 => self.copy_raw(2, out), // TAG_Short
            3 => self.copy_raw(4, out), // TAG_Int
            4 => self.copy_raw(8, out), // TAG_Long
            5 => self.copy_raw(4, out), // TAG_Float
            6 => self.copy_raw(8, out), // TAG_Double
            7 => {
                // TAG_Byte_Array
                let len_bytes = self.read_exact(4)?;
                let len = i32::from_be_bytes(len_bytes.try_into().unwrap());
                check_nbt_len("TAG_Byte_Array", len, 1)?;
                out.extend_from_slice(len_bytes);
                self.copy_raw(len as usize, out)
            }
            8 => {
                // TAG_String: unsigned 16-bit Modified UTF-8 byte length.
                let len_bytes = self.read_exact(2)?;
                let len = u16::from_be_bytes(len_bytes.try_into().unwrap()) as usize;
                out.extend_from_slice(len_bytes);
                self.copy_raw(len, out)
            }
            9 => {
                // TAG_List: element type, signed 32-bit length, payloads.
                let elem_type = self.read_u8()?;
                out.push(elem_type);
                let len_bytes = self.read_exact(4)?;
                let len = i32::from_be_bytes(len_bytes.try_into().unwrap());
                if len < 0 {
                    return Err(ProtoError::InvalidNbt(format!(
                        "negative TAG_List length {len}"
                    )));
                }
                if len as usize > MAX_ARRAY_LEN {
                    return Err(ProtoError::InvalidNbt(format!(
                        "TAG_List length {len} exceeds limit {MAX_ARRAY_LEN}"
                    )));
                }
                if len > 0 && elem_type == 0 {
                    return Err(ProtoError::InvalidNbt(
                        "non-empty TAG_List with TAG_End element type".into(),
                    ));
                }
                out.extend_from_slice(len_bytes);
                for _ in 0..len {
                    self.copy_nbt_payload(elem_type, out, depth + 1)?;
                }
                Ok(())
            }
            10 => {
                // TAG_Compound: named tags until TAG_End.
                loop {
                    let child_type = self.read_u8()?;
                    out.push(child_type);
                    if child_type == 0 {
                        return Ok(());
                    }
                    if !(1..=12).contains(&child_type) {
                        return Err(ProtoError::InvalidNbt(format!(
                            "unknown NBT tag type {child_type}"
                        )));
                    }
                    let name_len_bytes = self.read_exact(2)?;
                    let name_len = u16::from_be_bytes(name_len_bytes.try_into().unwrap()) as usize;
                    out.extend_from_slice(name_len_bytes);
                    self.copy_raw(name_len, out)?;
                    self.copy_nbt_payload(child_type, out, depth + 1)?;
                }
            }
            11 => {
                // TAG_Int_Array: signed 32-bit length, then length * 4 bytes.
                let len_bytes = self.read_exact(4)?;
                let len = i32::from_be_bytes(len_bytes.try_into().unwrap());
                check_nbt_len("TAG_Int_Array", len, 4)?;
                out.extend_from_slice(len_bytes);
                self.copy_raw(len as usize * 4, out)
            }
            12 => {
                // TAG_Long_Array: signed 32-bit length, then length * 8 bytes.
                let len_bytes = self.read_exact(4)?;
                let len = i32::from_be_bytes(len_bytes.try_into().unwrap());
                check_nbt_len("TAG_Long_Array", len, 8)?;
                out.extend_from_slice(len_bytes);
                self.copy_raw(len as usize * 8, out)
            }
            other => Err(ProtoError::InvalidNbt(format!(
                "unknown NBT tag type {other}"
            ))),
        }
    }

    /// Read protocol 47 entity metadata (key/type byte pairs ending in 0x7F).
    pub fn read_metadata(&mut self) -> Result<EntityMetadata> {
        let mut entries = Vec::new();
        loop {
            let header = self.read_u8()?;
            if header == 0x7f {
                break;
            }
            let kind = (header >> 5) & 0x07;
            let key = header & 0x1f;
            let value = match kind {
                0 => MetadataValue::Byte(self.read_i8()?),
                1 => MetadataValue::Short(self.read_i16()?),
                2 => MetadataValue::Int(self.read_i32()?),
                3 => MetadataValue::Float(self.read_f32()?),
                4 => MetadataValue::String(self.read_string()?),
                5 => MetadataValue::Slot(self.read_slot()?),
                6 => MetadataValue::Vector3i {
                    x: self.read_i32()?,
                    y: self.read_i32()?,
                    z: self.read_i32()?,
                },
                7 => MetadataValue::Rotation {
                    pitch: self.read_f32()?,
                    yaw: self.read_f32()?,
                    roll: self.read_f32()?,
                },
                _ => unreachable!("3-bit metadata kind"),
            };
            entries.push(EntityMetadataEntry { key, value });
        }
        Ok(EntityMetadata(entries))
    }
}

fn check_nbt_len(context: &str, len: i32, width: usize) -> Result<()> {
    if len < 0 {
        return Err(ProtoError::InvalidNbt(format!(
            "negative {context} length {len}"
        )));
    }
    let bytes = (len as usize).saturating_mul(width);
    if bytes > MAX_PACKET_SIZE {
        return Err(ProtoError::InvalidNbt(format!(
            "{context} length {len} exceeds packet limit"
        )));
    }
    Ok(())
}

fn length_from_i64(context: &'static str, len: i64) -> Result<usize> {
    if len < 0 {
        return Err(ProtoError::NegativeLength { context, len });
    }
    if len as u64 > MAX_ARRAY_LEN as u64 {
        return Err(ProtoError::LengthLimit {
            context,
            len: len as usize,
            limit: MAX_ARRAY_LEN,
        });
    }
    Ok(len as usize)
}

/// Growable packet writer. Every method returns `Result` so generated codecs
/// stay uniform; primitive writes never fail.
#[derive(Clone, Debug, Default)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
        }
    }

    pub fn into_inner(self) -> Vec<u8> {
        self.buf
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }

    #[inline]
    pub fn write_u8(&mut self, value: u8) -> Result<()> {
        self.buf.push(value);
        Ok(())
    }

    #[inline]
    pub fn write_i8(&mut self, value: i8) -> Result<()> {
        self.write_u8(value as u8)
    }

    #[inline]
    pub fn write_bool(&mut self, value: bool) -> Result<()> {
        self.write_u8(u8::from(value))
    }

    #[inline]
    pub fn write_u16(&mut self, value: u16) -> Result<()> {
        self.buf.extend_from_slice(&value.to_be_bytes());
        Ok(())
    }

    #[inline]
    pub fn write_i16(&mut self, value: i16) -> Result<()> {
        self.buf.extend_from_slice(&value.to_be_bytes());
        Ok(())
    }

    #[inline]
    pub fn write_i32(&mut self, value: i32) -> Result<()> {
        self.buf.extend_from_slice(&value.to_be_bytes());
        Ok(())
    }

    #[inline]
    pub fn write_i64(&mut self, value: i64) -> Result<()> {
        self.buf.extend_from_slice(&value.to_be_bytes());
        Ok(())
    }

    #[inline]
    pub fn write_f32(&mut self, value: f32) -> Result<()> {
        self.buf.extend_from_slice(&value.to_bits().to_be_bytes());
        Ok(())
    }

    #[inline]
    pub fn write_f64(&mut self, value: f64) -> Result<()> {
        self.buf.extend_from_slice(&value.to_bits().to_be_bytes());
        Ok(())
    }

    pub fn write_varint(&mut self, value: i32) -> Result<()> {
        let mut v = value as u32;
        loop {
            if v & !0x7f == 0 {
                self.buf.push(v as u8);
                return Ok(());
            }
            self.buf.push(((v & 0x7f) | 0x80) as u8);
            v >>= 7;
        }
    }

    pub fn write_varlong(&mut self, value: i64) -> Result<()> {
        let mut v = value as u64;
        loop {
            if v & !0x7f == 0 {
                self.buf.push(v as u8);
                return Ok(());
            }
            self.buf.push(((v & 0x7f) | 0x80) as u8);
            v >>= 7;
        }
    }

    /// Encode a VarInt-prefixed UTF-8 string.
    pub fn write_string(&mut self, value: &str) -> Result<()> {
        let chars = value.chars().count();
        if chars > MAX_STRING_CHARS {
            return Err(ProtoError::StringTooLong {
                chars,
                max: MAX_STRING_CHARS,
            });
        }
        let bytes = value.as_bytes();
        if bytes.len() > MAX_STRING_BYTES {
            return Err(ProtoError::LengthLimit {
                context: "string",
                len: bytes.len(),
                limit: MAX_STRING_BYTES,
            });
        }
        self.write_varint(bytes.len() as i32)?;
        self.buf.extend_from_slice(bytes);
        Ok(())
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> Result<()> {
        self.buf.extend_from_slice(bytes);
        Ok(())
    }

    pub fn write_len_varint(&mut self, len: usize, context: &'static str) -> Result<()> {
        if len > MAX_ARRAY_LEN {
            return Err(ProtoError::LengthLimit {
                context,
                len,
                limit: MAX_ARRAY_LEN,
            });
        }
        self.write_varint(len as i32)
    }

    pub fn write_len_i16(&mut self, len: usize, context: &'static str) -> Result<()> {
        if len > i16::MAX as usize {
            return Err(ProtoError::LengthLimit {
                context,
                len,
                limit: i16::MAX as usize,
            });
        }
        self.write_i16(len as i16)
    }

    pub fn write_len_i32(&mut self, len: usize, context: &'static str) -> Result<()> {
        if len > MAX_ARRAY_LEN {
            return Err(ProtoError::LengthLimit {
                context,
                len,
                limit: MAX_ARRAY_LEN,
            });
        }
        self.write_i32(len as i32)
    }

    /// VarInt-length-prefixed byte array.
    pub fn write_byte_array_varint(&mut self, bytes: &[u8], context: &'static str) -> Result<()> {
        self.write_len_varint(bytes.len(), context)?;
        self.write_bytes(bytes)
    }

    pub fn write_uuid(&mut self, value: &Uuid) -> Result<()> {
        self.write_bytes(value.as_bytes())
    }

    pub fn write_position(&mut self, value: BlockPos) -> Result<()> {
        self.write_i64(value.to_protocol_position())
    }

    pub fn write_vec3i16(&mut self, value: &Vec3i16) -> Result<()> {
        self.write_i16(value.x)?;
        self.write_i16(value.y)?;
        self.write_i16(value.z)
    }

    pub fn write_slot(&mut self, value: &Slot) -> Result<()> {
        if value.item_id < 0 {
            return self.write_i16(-1);
        }
        self.write_i16(value.item_id)?;
        self.write_i8(value.count)?;
        self.write_i16(value.damage)?;
        self.write_optional_nbt(value.nbt.as_deref())
    }

    /// Write a raw network NBT root (type byte, root name, payload).
    pub fn write_nbt(&mut self, raw: &[u8]) -> Result<()> {
        if raw.is_empty() || raw[0] == 0 {
            return Err(ProtoError::InvalidNbt(
                "raw network NBT must start with a non-End tag type".into(),
            ));
        }
        if raw.len() > MAX_PACKET_SIZE {
            return Err(ProtoError::LengthLimit {
                context: "NBT",
                len: raw.len(),
                limit: MAX_PACKET_SIZE,
            });
        }
        self.write_bytes(raw)
    }

    pub fn write_optional_nbt(&mut self, raw: Option<&[u8]>) -> Result<()> {
        match raw {
            Some(bytes) => self.write_nbt(bytes),
            None => self.write_u8(0),
        }
    }

    pub fn write_metadata(&mut self, metadata: &EntityMetadata) -> Result<()> {
        for entry in &metadata.0 {
            if entry.key > 0x1f {
                return Err(ProtoError::InvalidPacket(format!(
                    "entity metadata key {} does not fit in 5 bits",
                    entry.key
                )));
            }
            let header = (entry.value.type_id() << 5) | entry.key;
            self.write_u8(header)?;
            match &entry.value {
                MetadataValue::Byte(v) => self.write_i8(*v)?,
                MetadataValue::Short(v) => self.write_i16(*v)?,
                MetadataValue::Int(v) => self.write_i32(*v)?,
                MetadataValue::Float(v) => self.write_f32(*v)?,
                MetadataValue::String(v) => self.write_string(v)?,
                MetadataValue::Slot(v) => self.write_slot(v)?,
                MetadataValue::Vector3i { x, y, z } => {
                    self.write_i32(*x)?;
                    self.write_i32(*y)?;
                    self.write_i32(*z)?;
                }
                MetadataValue::Rotation { pitch, yaw, roll } => {
                    self.write_f32(*pitch)?;
                    self.write_f32(*yaw)?;
                    self.write_f32(*roll)?;
                }
            }
        }
        self.write_u8(0x7f)
    }
}

/// 3 x i16 velocity vector used by spawn/velocity packets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vec3i16 {
    pub x: i16,
    pub y: i16,
    pub z: i16,
}

/// A protocol 47 item stack.
///
/// `nbt` holds the complete optional network-NBT representation when present:
/// tag type byte, root name and payload. `None` encodes as a single zero byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub item_id: i16,
    pub count: i8,
    pub damage: i16,
    pub nbt: Option<Vec<u8>>,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            item_id: -1,
            count: 0,
            damage: 0,
            nbt: None,
        }
    }
}

impl Slot {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn new(item_id: i16, count: i8, damage: i16) -> Self {
        Self {
            item_id,
            count,
            damage,
            nbt: None,
        }
    }

    pub fn with_nbt(item_id: i16, count: i8, damage: i16, nbt: Vec<u8>) -> Self {
        Self {
            item_id,
            count,
            damage,
            nbt: Some(nbt),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.item_id < 0
    }
}

/// Entity metadata entries in wire order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityMetadata(pub Vec<EntityMetadataEntry>);

#[derive(Clone, Debug, PartialEq)]
pub struct EntityMetadataEntry {
    /// 5-bit metadata key (0..=31).
    pub key: u8,
    pub value: MetadataValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MetadataValue {
    Byte(i8),
    Short(i16),
    Int(i32),
    Float(f32),
    String(String),
    Slot(Slot),
    Vector3i { x: i32, y: i32, z: i32 },
    Rotation { pitch: f32, yaw: f32, roll: f32 },
}

impl MetadataValue {
    pub fn type_id(&self) -> u8 {
        match self {
            Self::Byte(_) => 0,
            Self::Short(_) => 1,
            Self::Int(_) => 2,
            Self::Float(_) => 3,
            Self::String(_) => 4,
            Self::Slot(_) => 5,
            Self::Vector3i { .. } => 6,
            Self::Rotation { .. } => 7,
        }
    }
}
