//! Wire-format tests for protocol 47 primitives and composite codecs.

use rc_core::BlockPos;
use rc_proto::{
    EntityMetadata, EntityMetadataEntry, MetadataValue, ProtoError, Reader, Slot, Vec3i16, Writer,
    MAX_ARRAY_LEN, MAX_STRING_BYTES, MAX_STRING_CHARS,
};
use uuid::Uuid;

fn write_varint(value: i32) -> Vec<u8> {
    let mut w = Writer::new();
    w.write_varint(value).unwrap();
    w.into_inner()
}

#[test]
fn varint_known_encodings_and_roundtrip() {
    let cases: &[(i32, &[u8])] = &[
        (0, &[0x00]),
        (1, &[0x01]),
        (127, &[0x7f]),
        (128, &[0x80, 0x01]),
        (255, &[0xff, 0x01]),
        (25565, &[0xdd, 0xc7, 0x01]),
        (2_097_151, &[0xff, 0xff, 0x7f]),
        (i32::MAX, &[0xff, 0xff, 0xff, 0xff, 0x07]),
        (-1, &[0xff, 0xff, 0xff, 0xff, 0x0f]),
        (i32::MIN, &[0x80, 0x80, 0x80, 0x80, 0x08]),
    ];
    for (value, expected) in cases {
        let encoded = write_varint(*value);
        assert_eq!(&encoded, expected, "encoding {value}");
        let mut r = Reader::new(&encoded);
        assert_eq!(r.read_varint().unwrap(), *value, "decoding {value}");
        assert!(r.is_empty());
    }
}

#[test]
fn varint_rejects_truncated_and_overlong() {
    let mut r = Reader::new(&[0x80]);
    assert!(matches!(
        r.read_varint(),
        Err(ProtoError::UnexpectedEof {
            needed: 1,
            remaining: 0
        })
    ));
    let mut r = Reader::new(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01]);
    assert!(matches!(r.read_varint(), Err(ProtoError::VarIntTooLong)));
}

#[test]
fn varlong_known_encodings_and_roundtrip() {
    let mut w = Writer::new();
    w.write_varlong(i64::MAX).unwrap();
    assert_eq!(
        w.as_slice(),
        &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f]
    );
    w.clear();
    w.write_varlong(-1).unwrap();
    assert_eq!(
        w.as_slice(),
        &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]
    );
    for value in [
        0i64,
        1,
        127,
        128,
        2_147_483_647,
        -2_147_483_648,
        i64::MIN,
        i64::MAX,
        -1,
        42,
    ] {
        let mut w = Writer::new();
        w.write_varlong(value).unwrap();
        let mut r = Reader::new(w.as_slice());
        assert_eq!(r.read_varlong().unwrap(), value);
        assert!(r.is_empty());
    }
    let mut r = Reader::new(&[0xff; 11]);
    assert!(matches!(r.read_varlong(), Err(ProtoError::VarLongTooLong)));
}

#[test]
fn strings_roundtrip_and_enforce_limits() {
    let mut w = Writer::new();
    w.write_string("").unwrap();
    w.write_string("hello").unwrap();
    w.write_string("§aGrüße 世界 🧱").unwrap();
    assert_eq!(&w.as_slice()[..6], &[0x00, 0x05, b'h', b'e', b'l', b'l']);
    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_string().unwrap(), "");
    assert_eq!(r.read_string().unwrap(), "hello");
    assert_eq!(r.read_string().unwrap(), "§aGrüße 世界 🧱");
    assert!(r.is_empty());

    let too_long = "a".repeat(MAX_STRING_CHARS + 1);
    assert!(matches!(
        Writer::new().write_string(&too_long),
        Err(ProtoError::StringTooLong {
            chars: 32_768,
            max: MAX_STRING_CHARS
        })
    ));

    // 32767 four-byte code points fit exactly in MAX_STRING_BYTES.
    let mut w = Writer::new();
    w.write_string(&"🧱".repeat(MAX_STRING_CHARS)).unwrap();
    assert_eq!(
        w.len(),
        write_varint(MAX_STRING_BYTES as i32).len() + MAX_STRING_BYTES
    );
    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_string().unwrap().chars().count(), MAX_STRING_CHARS);

    let mut r = Reader::new(&[0xff, 0xff, 0xff, 0xff, 0x0f]);
    assert!(matches!(
        r.read_string(),
        Err(ProtoError::NegativeLength { .. })
    ));

    let mut too_big = Writer::new();
    too_big.write_varint((MAX_STRING_BYTES + 1) as i32).unwrap();
    let mut r = Reader::new(too_big.as_slice());
    assert!(matches!(
        r.read_string(),
        Err(ProtoError::LengthLimit { .. })
    ));

    let mut r = Reader::new(&[0x02, 0xff, 0xfe]);
    assert!(matches!(r.read_string(), Err(ProtoError::InvalidUtf8(_))));

    let mut r = Reader::new(&[0x05, b'a', b'b']);
    assert!(matches!(
        r.read_string(),
        Err(ProtoError::UnexpectedEof { .. })
    ));
}

#[test]
fn finish_reports_trailing_bytes() {
    let mut r = Reader::new(&[1, 2, 3]);
    assert_eq!(r.read_u8().unwrap(), 1);
    assert!(matches!(
        r.finish(),
        Err(ProtoError::TrailingBytes { remaining: 2 })
    ));
    r.read_rest();
    assert!(r.finish().is_ok());
}

#[test]
fn primitives_and_len_prefixes() {
    let mut w = Writer::new();
    w.write_u8(0xab).unwrap();
    w.write_i8(-2).unwrap();
    w.write_bool(true).unwrap();
    w.write_bool(false).unwrap();
    w.write_u16(0x1234).unwrap();
    w.write_i16(-12345).unwrap();
    w.write_i32(-123_456_789).unwrap();
    w.write_i64(-123_456_789_012_345).unwrap();
    w.write_f32(1.5).unwrap();
    w.write_f64(-2.25).unwrap();
    w.write_len_i16(7, "len16").unwrap();
    w.write_len_i32(9, "len32").unwrap();
    w.write_byte_array_varint(&[9, 8, 7], "bytes").unwrap();
    assert_eq!(&w.as_slice()[..4], &[0xab, 0xfe, 0x01, 0x00]);

    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_u8().unwrap(), 0xab);
    assert_eq!(r.read_i8().unwrap(), -2);
    assert!(r.read_bool().unwrap());
    assert!(!r.read_bool().unwrap());
    assert_eq!(r.read_u16().unwrap(), 0x1234);
    assert_eq!(r.read_i16().unwrap(), -12345);
    assert_eq!(r.read_i32().unwrap(), -123_456_789);
    assert_eq!(r.read_i64().unwrap(), -123_456_789_012_345);
    assert_eq!(r.read_f32().unwrap(), 1.5);
    assert_eq!(r.read_f64().unwrap(), -2.25);
    assert_eq!(r.read_len_i16("len16").unwrap(), 7);
    assert_eq!(r.read_len_i32("len32").unwrap(), 9);
    assert_eq!(r.read_byte_array_varint("bytes").unwrap(), vec![9, 8, 7]);
    assert!(r.is_empty());

    let mut r = Reader::new(&[0xff, 0xff]);
    assert!(matches!(
        r.read_len_i16("len16"),
        Err(ProtoError::NegativeLength { .. })
    ));
    assert!(Writer::new().write_len_i16(40_000, "len16").is_err());
    assert!(Writer::new()
        .write_len_i32(MAX_ARRAY_LEN + 1, "len32")
        .is_err());
}

#[test]
fn position_uuid_and_vector_roundtrip() {
    let pos = BlockPos::new(123, 45, -678);
    let manual = ((123i64 & 0x3ff_ffff) << 38) | ((45i64 & 0xfff) << 26) | (-678i64 & 0x3ff_ffff);
    let mut w = Writer::new();
    w.write_position(pos).unwrap();
    assert_eq!(w.as_slice(), &manual.to_be_bytes());
    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_position().unwrap(), pos);

    // Out-of-range signed coordinates round-trip through the packed 64 bits.
    for pos in [
        BlockPos::new(-30_000_000, 255, 29_999_999),
        BlockPos::new(0, 0, 0),
        BlockPos::new(-1, -64, 1),
    ] {
        let mut w = Writer::new();
        w.write_position(pos).unwrap();
        let mut r = Reader::new(w.as_slice());
        assert_eq!(r.read_position().unwrap(), pos);
    }

    let uuid = Uuid::from_bytes([0x10; 16]);
    let mut w = Writer::new();
    w.write_uuid(&uuid).unwrap();
    assert_eq!(w.as_slice(), &[0x10; 16]);
    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_uuid().unwrap(), uuid);

    let v = Vec3i16 {
        x: -32000,
        y: 0,
        z: 32000,
    };
    let mut w = Writer::new();
    w.write_vec3i16(&v).unwrap();
    assert_eq!(w.len(), 6);
    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_vec3i16().unwrap(), v);
}

#[test]
fn slot_encoding_roundtrip() {
    let mut w = Writer::new();
    w.write_slot(&Slot::empty()).unwrap();
    assert_eq!(w.as_slice(), &[0xff, 0xff]);
    let mut r = Reader::new(&[0xff, 0xff, 0x12, 0x34]);
    assert!(r.read_slot().unwrap().is_empty());
    assert_eq!(r.read_u16().unwrap(), 0x1234);

    let plain = Slot::new(276, 1, 7);
    let mut w = Writer::new();
    w.write_slot(&plain).unwrap();
    assert_eq!(w.as_slice(), &[0x01, 0x14, 0x01, 0x00, 0x07, 0x00]);
    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_slot().unwrap(), plain);

    // Compound NBT root, empty name, one TAG_End byte.
    let nbt = vec![0x0a, 0x00, 0x00, 0x00];
    let with_nbt = Slot::with_nbt(264, 3, 0, nbt);
    let mut w = Writer::new();
    w.write_slot(&with_nbt).unwrap();
    assert_eq!(&w.as_slice()[..5], &[0x01, 0x08, 0x03, 0x00, 0x00]);
    assert_eq!(w.len(), 2 + 1 + 2 + 4);
    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_slot().unwrap(), with_nbt);
    assert!(r.finish().is_ok());

    // Non-empty NBT in a slot.
    let named = vec![0x0a, 0x00, 0x00, 0x03, 0x00, 0x01, b'x', 0, 0, 0, 1, 0x00];
    let with_nbt = Slot::with_nbt(1, 1, 0, named);
    let mut w = Writer::new();
    w.write_slot(&with_nbt).unwrap();
    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_slot().unwrap(), with_nbt);

    // A present item id with no count/damage/NBT is truncated.
    let mut r = Reader::new(&[0x00, 0x01, 0x01, 0x00, 0x00]);
    assert!(matches!(
        r.read_slot(),
        Err(ProtoError::UnexpectedEof { .. })
    ));
}

#[test]
fn metadata_all_types_roundtrip() {
    let metadata = EntityMetadata(vec![
        EntityMetadataEntry {
            key: 0,
            value: MetadataValue::Byte(-7),
        },
        EntityMetadataEntry {
            key: 1,
            value: MetadataValue::Short(-300),
        },
        EntityMetadataEntry {
            key: 2,
            value: MetadataValue::Int(123_456),
        },
        EntityMetadataEntry {
            key: 3,
            value: MetadataValue::Float(2.5),
        },
        EntityMetadataEntry {
            key: 4,
            value: MetadataValue::String("Zombie".into()),
        },
        EntityMetadataEntry {
            key: 5,
            value: MetadataValue::Slot(Slot::new(1, 2, 3)),
        },
        EntityMetadataEntry {
            key: 6,
            value: MetadataValue::Vector3i { x: 1, y: -2, z: 3 },
        },
        EntityMetadataEntry {
            key: 7,
            value: MetadataValue::Rotation {
                pitch: 10.0,
                yaw: 20.0,
                roll: 30.0,
            },
        },
    ]);
    let mut w = Writer::new();
    w.write_metadata(&metadata).unwrap();
    let bytes = w.into_inner();
    // Header = (type << 5) | key; first entry is Byte at key 0.
    assert_eq!(bytes[0], 0x00);
    assert_eq!(*bytes.last().unwrap(), 0x7f);
    let mut r = Reader::new(&bytes);
    assert_eq!(r.read_metadata().unwrap(), metadata);
    assert!(r.is_empty());

    // Exact layout of a Short entry (key 3) and the terminator.
    let mut w = Writer::new();
    w.write_metadata(&EntityMetadata(vec![EntityMetadataEntry {
        key: 3,
        value: MetadataValue::Short(0x0102),
    }]))
    .unwrap();
    assert_eq!(w.as_slice(), &[0x23, 0x01, 0x02, 0x7f]);

    let mut w = Writer::new();
    w.write_metadata(&EntityMetadata::default()).unwrap();
    assert_eq!(w.as_slice(), &[0x7f]);
    let mut r = Reader::new(&[0x7f]);
    assert_eq!(r.read_metadata().unwrap(), EntityMetadata::default());

    let too_big_key = EntityMetadata(vec![EntityMetadataEntry {
        key: 32,
        value: MetadataValue::Byte(0),
    }]);
    assert!(matches!(
        Writer::new().write_metadata(&too_big_key),
        Err(ProtoError::InvalidPacket(_))
    ));

    // Missing terminator.
    let mut r = Reader::new(&[0x00, 0x01]);
    assert!(matches!(
        r.read_metadata(),
        Err(ProtoError::UnexpectedEof { .. })
    ));

    // Slot entry with an item: header 0xa2 (Slot type 5, key 2), then slot bytes.
    let entry = EntityMetadata(vec![EntityMetadataEntry {
        key: 2,
        value: MetadataValue::Slot(Slot::new(1, 1, 0)),
    }]);
    let mut w = Writer::new();
    w.write_metadata(&entry).unwrap();
    assert_eq!(
        w.as_slice(),
        &[0xa2, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00, 0x7f]
    );
    let mut r = Reader::new(w.as_slice());
    assert_eq!(r.read_metadata().unwrap(), entry);
}
