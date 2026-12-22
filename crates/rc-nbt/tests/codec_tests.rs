use rc_nbt::*;
use std::io::Cursor;

fn hello_world() -> Tag {
    let mut root = Compound::new();
    root.insert("hello".into(), Tag::String("Bananrama".into()));
    Tag::Compound(root)
}

fn kitchen_sink() -> Tag {
    let mut inner = Compound::new();
    inner.insert("name".into(), Tag::String("inner \0 café 😀".into()));
    inner.insert("flag".into(), Tag::Byte(1));

    let mut root = Compound::new();
    root.insert("byte".into(), Tag::Byte(-5));
    root.insert("short".into(), Tag::Short(-12_345));
    root.insert("int".into(), Tag::Int(0x1234_5678));
    root.insert("long".into(), Tag::Long(-8_123_456_789_012_345));
    root.insert("float".into(), Tag::Float(1.5));
    root.insert("double".into(), Tag::Double(-2.25));
    root.insert(
        "bytes".into(),
        Tag::ByteArray(vec![0, 1, 127, 128, 254, 255]),
    );
    root.insert("string".into(), Tag::String("hé\0llo 😀 €".into()));
    root.insert(
        "list_ints".into(),
        Tag::List(vec![Tag::Int(1), Tag::Int(-2), Tag::Int(i32::MAX)]),
    );
    root.insert(
        "list_strings".into(),
        Tag::List(vec![Tag::String("a".into()), Tag::String("b".into())]),
    );
    root.insert(
        "list_lists".into(),
        Tag::List(vec![
            Tag::List(vec![Tag::Byte(1)]),
            Tag::List(vec![Tag::Byte(2), Tag::Byte(3)]),
        ]),
    );
    root.insert("empty_list".into(), Tag::List(vec![]));
    root.insert("nested".into(), Tag::Compound(inner));
    root.insert(
        "ints".into(),
        Tag::IntArray(vec![i32::MIN, -1, 0, 7, i32::MAX]),
    );
    root.insert(
        "longs".into(),
        Tag::LongArray(vec![i64::MIN, -1, 0, i64::MAX]),
    );
    Tag::Compound(root)
}

#[test]
fn golden_hello_world_named_bytes() {
    let mut bytes = Vec::new();
    write_named(&mut bytes, "hello", &hello_world()).unwrap();
    #[rustfmt::skip]
    let expected: Vec<u8> = vec![
        0x0a, 0x00, 0x05, b'h', b'e', b'l', b'l', b'o',
        0x08, 0x00, 0x05, b'h', b'e', b'l', b'l', b'o',
        0x00, 0x09, b'B', b'a', b'n', b'a', b'n', b'r', b'a', b'm', b'a',
        0x00,
    ];
    assert_eq!(bytes, expected);

    let (name, decoded) = read_named(&mut Cursor::new(&bytes)).unwrap();
    assert_eq!(name, "hello");
    assert_eq!(decoded, hello_world());
}

#[test]
fn empty_compound_named_and_network_forms() {
    let tag = Tag::compound();
    let mut named = Vec::new();
    write_named(&mut named, "", &tag).unwrap();
    assert_eq!(named, [0x0a, 0x00, 0x00, 0x00]);

    let network = to_bytes(&tag).unwrap();
    assert_eq!(network, [0x0a, 0x00]);
    assert_eq!(from_bytes(&network).unwrap(), tag);
    assert_eq!(to_bytes(&Tag::End).unwrap(), [0x00]);
    assert_eq!(from_bytes(&[0x00]).unwrap(), Tag::End);
}

#[test]
fn all_thirteen_tag_types_round_trip() {
    let tag = kitchen_sink();
    let mut bytes = Vec::new();
    write_named(&mut bytes, "root", &tag).unwrap();
    let (name, decoded) = read_named(&mut Cursor::new(&bytes)).unwrap();
    assert_eq!(name, "root");
    assert_eq!(decoded, tag);

    // Network (unnamed) form carries the same payload without the root name.
    let network = to_bytes(&tag).unwrap();
    assert_eq!(network[0], TAG_COMPOUND);
    assert_eq!(from_bytes(&network).unwrap(), tag);

    // Network form is exactly the named form minus the root name bytes.
    assert_eq!(named_payload_offset("root"), 7);
    assert_eq!(&bytes[7..], &network[1..]);

    // Accessors and path helper.
    assert_eq!(tag.path("nested.flag").and_then(Tag::as_byte), Some(1));
    assert_eq!(
        tag.get("string").and_then(Tag::as_str),
        Some("hé\0llo 😀 €")
    );
    assert_eq!(
        tag.get("ints").and_then(Tag::as_int_array).unwrap().len(),
        5
    );
    assert_eq!(tag.path("nested.missing"), None);
    assert_eq!(tag.id(), TAG_COMPOUND);
}

fn named_payload_offset(root_name: &str) -> usize {
    1 + 2 + root_name.len()
}

#[test]
fn every_scalar_and_array_tag_has_expected_wire_encoding() {
    // Named empty-root values to check exact big-endian payload bytes.
    // Each vector starts with the tag id and the two zero bytes of the empty
    // root name.
    let cases: Vec<(Tag, Vec<u8>)> = vec![
        (Tag::Byte(-1), vec![0x01, 0x00, 0x00, 0xff]),
        (Tag::Short(-2), vec![0x02, 0x00, 0x00, 0xff, 0xfe]),
        (
            Tag::Int(0x0102_0304),
            vec![0x03, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04],
        ),
        (
            Tag::Long(0x0102_0304_0506_0708),
            vec![
                0x04, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08,
            ],
        ),
        (
            Tag::Float(1.0),
            vec![0x05, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00],
        ),
        (
            Tag::Double(1.0),
            vec![
                0x06, 0x00, 0x00, 0x3f, 0xf0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
        ),
        (
            Tag::ByteArray(vec![1, 2, 3]),
            vec![0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 1, 2, 3],
        ),
        (
            Tag::String("A".into()),
            vec![0x08, 0x00, 0x00, 0x00, 0x01, b'A'],
        ),
        (
            Tag::List(vec![Tag::Short(7), Tag::Short(8)]),
            vec![
                0x09, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 0x07, 0x00, 0x08,
            ],
        ),
        (
            Tag::IntArray(vec![1, -1]),
            vec![
                0x0b, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0, 0, 0, 1, 0xff, 0xff, 0xff, 0xff,
            ],
        ),
        (
            Tag::LongArray(vec![1]),
            vec![
                0x0c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 1,
            ],
        ),
    ];
    for (tag, expected) in cases {
        let mut out = Vec::new();
        write_named(&mut out, "", &tag).unwrap();
        assert_eq!(out, expected, "encoding mismatch for {tag:?}");
        let (name, decoded) = read_named(&mut Cursor::new(&out)).unwrap();
        assert_eq!(name, "");
        assert_eq!(decoded, tag);
    }
}

#[test]
fn large_byte_array_round_trip() {
    let data: Vec<u8> = (0..200_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let tag = Tag::ByteArray(data);
    let bytes = to_bytes(&tag).unwrap();
    assert_eq!(bytes.len(), 1 + 4 + 200_000);
    assert_eq!(from_bytes(&bytes).unwrap(), tag);
}

#[test]
fn modified_utf8_strings_use_surrogate_pairs_and_c0_80() {
    let tag = Tag::String("A\0é€😀".into());
    let bytes = to_bytes(&tag).unwrap();
    assert_eq!(
        bytes,
        vec![
            0x08, 0x00, 0x0e, // string tag, 14 encoded bytes
            b'A', 0xc0, 0x80, 0xc3, 0xa9, 0xe2, 0x82, 0xac, 0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80
        ]
    );
    assert_eq!(from_bytes(&bytes).unwrap(), tag);
}

#[test]
fn gzip_and_zlib_streams_round_trip() {
    let tag = kitchen_sink();
    for root_name in ["", "Level", "with 😀 unicode"] {
        let mut gz = Vec::new();
        write_gzip(&mut gz, root_name, &tag).unwrap();
        assert_eq!(&gz[..2], &[0x1f, 0x8b]);
        let (name, decoded) = read_gzip(&mut Cursor::new(&gz)).unwrap();
        assert_eq!(name, root_name);
        assert_eq!(decoded, tag);

        let mut zl = Vec::new();
        write_zlib(&mut zl, root_name, &tag).unwrap();
        let (name, decoded) = read_zlib(&mut Cursor::new(&zl)).unwrap();
        assert_eq!(name, root_name);
        assert_eq!(decoded, tag);
    }
}

#[test]
fn corrupt_and_truncated_inputs_are_rejected() {
    assert!(from_bytes(&[]).is_err());
    assert!(from_bytes(&[13, 0]).is_err());

    // Network-mode root compound with corrupt entries.
    let cases: Vec<Vec<u8>> = vec![
        // Byte array with negative length.
        vec![10, 7, 0, 1, b'a', 0xff, 0xff, 0xff, 0xff, 0],
        // Byte array declaring 5 bytes, only 2 present.
        vec![10, 7, 0, 1, b'a', 0, 0, 0, 5, 1, 2],
        // Byte array length beyond the safety limit.
        vec![10, 7, 0, 1, b'a', 0x7f, 0xff, 0xff, 0xff, 0],
        // Int array negative length.
        vec![10, 11, 0, 1, b'a', 0xff, 0xff, 0xff, 0xff, 0],
        // Long array huge length.
        vec![10, 12, 0, 1, b'a', 0x7f, 0xff, 0xff, 0xff, 0],
        // List with too many elements.
        vec![10, 9, 0, 1, b'a', 3, 0x00, 0x4c, 0x4b, 0x41, 0],
        // List of TAG_End with non-zero length.
        vec![10, 9, 0, 1, b'a', 0, 0, 0, 0, 1, 0],
        // Unknown element type inside a list.
        vec![10, 9, 0, 1, b'a', 13, 0, 0, 0, 0, 0],
        // Compound entry with unknown tag type.
        vec![10, 13, 0, 1, b'a', 0],
        // Truncated string length.
        vec![10, 8, 0, 1, b'a', 0],
        // Truncated string payload.
        vec![10, 8, 0, 1, b'a', 0, 5, b'x'],
        // Truncated int payload.
        vec![10, 3, 0, 1, b'a', 0, 0],
        // Missing compound terminator.
        vec![10, 1, 0, 1, b'a', 5],
    ];
    for (i, bytes) in cases.iter().enumerate() {
        let err = from_bytes(bytes)
            .err()
            .unwrap_or_else(|| panic!("corrupt case {i} unexpectedly parsed: {bytes:?}"));
        assert!(
            matches!(err, NbtError::Invalid(_)),
            "corrupt case {i} should be an Invalid error, got {err:?}"
        );
    }
}

#[test]
fn trailing_bytes_are_rejected_by_from_bytes_but_not_by_stream_readers() {
    let mut bytes = to_bytes(&hello_world()).unwrap();
    bytes.push(0x00);
    assert!(matches!(from_bytes(&bytes), Err(NbtError::Invalid(_))));
    // read_network consumes one root from a stream and leaves the rest.
    let mut cursor = Cursor::new(&bytes);
    let tag = read_network(&mut cursor).unwrap();
    assert_eq!(tag, hello_world());
    assert_eq!(cursor.position() as usize, bytes.len() - 1);
}

#[test]
fn depth_limit_blocks_stack_exhaustion_in_both_directions() {
    fn nest(levels: usize) -> Tag {
        let mut tag = Tag::compound();
        for _ in 0..levels {
            let mut parent = Compound::new();
            parent.insert("v".into(), tag);
            tag = Tag::Compound(parent);
        }
        tag
    }

    // Root at depth 0; 64 nested compounds are accepted, 65 are rejected.
    let ok = nest(64);
    let bytes = to_bytes(&ok).expect("depth 64 is accepted");
    assert_eq!(from_bytes(&bytes).unwrap(), ok);
    let too_deep = nest(65);
    assert!(matches!(to_bytes(&too_deep), Err(NbtError::Invalid(_))));

    // Craft raw bytes that exceed the limit without building a Rust tree.
    let mut raw = vec![TAG_COMPOUND];
    for _ in 0..66 {
        raw.extend_from_slice(&[TAG_COMPOUND, 0x00, 0x00]);
    }
    raw.extend(std::iter::repeat(0u8).take(67));
    let err = from_bytes(&raw).unwrap_err();
    assert!(matches!(err, NbtError::Invalid(_)), "got {err:?}");
    assert!(err.to_string().contains("depth"), "unexpected error: {err}");
}

#[test]
fn writer_rejects_invalid_values_and_corrupt_compressed_streams() {
    let mixed = Tag::List(vec![Tag::Int(1), Tag::String("x".into())]);
    assert!(matches!(to_bytes(&mixed), Err(NbtError::Invalid(_))));

    let mut root = Compound::new();
    root.insert("bad".into(), Tag::End);
    assert!(matches!(
        to_bytes(&Tag::Compound(root)),
        Err(NbtError::Invalid(_))
    ));

    // Invalid compressed inputs.
    assert!(read_gzip(&mut Cursor::new(b"not gzip")).is_err());
    assert!(read_zlib(&mut Cursor::new(b"not zlib")).is_err());

    // A valid gzip stream of non-NBT bytes is still invalid NBT.
    let mut gz = Vec::new();
    write_gzip(&mut gz, "", &hello_world()).unwrap();
    // Truncate the gzip trailer; decoding must fail.
    gz.truncate(gz.len() - 4);
    assert!(read_gzip(&mut Cursor::new(&gz)).is_err());
}

#[test]
fn accessors_insert_remove_and_conversions() {
    let mut tag = Tag::compound();
    tag.insert("a", Tag::from(7i32));
    tag.insert("b", Tag::from("text"));
    tag.insert("c", Tag::from(true));
    assert_eq!(tag.get("a").and_then(Tag::as_int), Some(7));
    assert_eq!(tag.get("c").and_then(Tag::as_byte), Some(1));
    assert_eq!(tag.remove("b"), Some(Tag::String("text".into())));
    assert_eq!(tag.remove("b"), None);
    assert!(tag.get("b").is_none());
    assert_eq!(Tag::from(1.5f64).as_double(), Some(1.5));
    assert_eq!(
        Tag::from(vec![1i64, 2]).as_long_array(),
        Some(&[1i64, 2][..])
    );
    assert_eq!(Tag::compound().as_int(), None);
    assert_eq!(Tag::Int(3).insert("x", Tag::Int(1)), None);
}
