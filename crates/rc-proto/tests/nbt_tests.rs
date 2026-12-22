//! Tests for the raw network-NBT skipper in protocol 47 slots and metadata.

use rc_proto::{ProtoError, Reader, Writer, MAX_PACKET_SIZE};

const SAMPLE_NBT: &[u8] = &[
    0x0a, 0x00, 0x00, // TAG_Compound, root name ""
    0x03, 0x00, 0x01, b'a', 0x00, 0x00, 0x00, 0x05, // TAG_Int "a" = 5
    0x08, 0x00, 0x04, b'n', b'a', b'm', b'e', 0x00, 0x03, b'B', b'o', b'b', // TAG_String
    0x09, 0x00, 0x04, b'l', b'i', b's', b't', 0x0a, 0x00, 0x00, 0x00,
    0x02, // TAG_List<Compound>[2]
    0x01, 0x00, 0x01, b'x', 0x07, //   compound 0: TAG_Byte "x" = 7
    0x00, //   end compound 0
    0x00, //   end compound 1 (empty)
    0x00, // end root compound
];

#[test]
fn nbt_skipping_preserves_exact_wire_bytes() {
    let mut r = Reader::new(SAMPLE_NBT);
    assert_eq!(r.read_nbt().unwrap(), SAMPLE_NBT);
    assert!(r.is_empty());

    let mut with_optional = vec![0xff];
    with_optional.extend_from_slice(SAMPLE_NBT);
    with_optional.push(0x42);
    let mut r = Reader::new(&with_optional);
    assert_eq!(r.read_u8().unwrap(), 0xff);
    assert_eq!(r.read_optional_nbt().unwrap().as_deref(), Some(SAMPLE_NBT));
    assert_eq!(r.read_u8().unwrap(), 0x42);
    assert!(r.is_empty());

    let mut none = Reader::new(&[0x00, 0x99]);
    assert_eq!(none.read_optional_nbt().unwrap(), None);
    assert_eq!(none.read_u8().unwrap(), 0x99);

    // Root tag with a non-empty name is consumed and preserved too.
    let named = [0x01, 0x00, 0x03, b'a', b'b', b'c', 0x7f];
    let mut r = Reader::new(&named);
    assert_eq!(r.read_nbt().unwrap(), named);
    assert!(r.is_empty());

    // Non-compound root tag (TAG_Long).
    let long_root = [0x04, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 1];
    let mut r = Reader::new(&long_root);
    assert_eq!(r.read_nbt().unwrap(), long_root);

    // Arrays: TAG_Byte_Array, TAG_Int_Array, TAG_Long_Array.
    let byte_array: &[u8] = &[
        0x07, 0x00, 0x00, // TAG_Byte_Array, empty root name
        0x00, 0x00, 0x00, 0x03, 1, 2, 3,
    ];
    let int_array: &[u8] = &[
        0x0b, 0x00, 0x00, // TAG_Int_Array, empty root name
        0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0xff, 0xff, 0xff, 0xff,
    ];
    let long_array: &[u8] = &[
        0x0c, 0x00, 0x00, // TAG_Long_Array, empty root name
        0x00, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 9,
    ];
    let arrays: &[&[u8]] = &[byte_array, int_array, long_array];
    for a in arrays {
        let mut r = Reader::new(a);
        assert_eq!(&r.read_nbt().unwrap(), *a);
        assert!(r.is_empty());
    }

    // Empty list with TAG_End element type is legal NBT.
    let empty_list = [0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    let mut r = Reader::new(&empty_list);
    assert_eq!(r.read_nbt().unwrap(), empty_list);
}

#[test]
fn nbt_skipping_rejects_malformed_data() {
    // Unknown root type.
    let mut r = Reader::new(&[0x0d, 0x00, 0x00, 0x00]);
    assert!(matches!(r.read_nbt(), Err(ProtoError::InvalidNbt(_))));

    // End tag is not a valid root for read_nbt.
    let mut r = Reader::new(&[0x00]);
    assert!(matches!(r.read_nbt(), Err(ProtoError::InvalidNbt(_))));

    // Truncated root name.
    let mut r = Reader::new(&[0x0a, 0x00]);
    assert!(matches!(
        r.read_nbt(),
        Err(ProtoError::UnexpectedEof { .. })
    ));

    // Negative list length.
    let bad_list = [0x09, 0x00, 0x00, 0x01, 0xff, 0xff, 0xff, 0xff];
    let mut r = Reader::new(&bad_list);
    assert!(matches!(r.read_nbt(), Err(ProtoError::InvalidNbt(_))));

    // Non-empty list of TAG_End.
    let bad_elem = [0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01];
    let mut r = Reader::new(&bad_elem);
    assert!(matches!(r.read_nbt(), Err(ProtoError::InvalidNbt(_))));

    // Unknown child tag type in a compound.
    let bad_child = [0x0a, 0x00, 0x00, 0x0d, 0x00, 0x00];
    let mut r = Reader::new(&bad_child);
    assert!(matches!(r.read_nbt(), Err(ProtoError::InvalidNbt(_))));

    // Declared byte-array length far beyond the packet limit.
    let mut huge = vec![0x07, 0x00, 0x00];
    huge.extend_from_slice(&i32::MAX.to_be_bytes());
    let mut r = Reader::new(&huge);
    assert!(matches!(r.read_nbt(), Err(ProtoError::InvalidNbt(_))));

    // A compound that never ends runs out of input.
    let unterminated = [0x0a, 0x00, 0x00, 0x01, 0x00, 0x01, b'x', 0x01];
    let mut r = Reader::new(&unterminated);
    assert!(matches!(
        r.read_nbt(),
        Err(ProtoError::UnexpectedEof { .. })
    ));

    // Deeply nested lists hit the depth limit instead of recursing forever.
    let mut deep = vec![0x09, 0x00, 0x00];
    for _ in 0..600 {
        deep.extend_from_slice(&[0x09, 0x00, 0x00, 0x00, 0x01]);
    }
    deep.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x00]);
    let mut r = Reader::new(&deep);
    assert!(matches!(r.read_nbt(), Err(ProtoError::InvalidNbt(_))));
}

#[test]
fn writer_nbt_validation() {
    let mut w = Writer::new();
    assert!(matches!(w.write_nbt(&[]), Err(ProtoError::InvalidNbt(_))));
    assert!(matches!(
        w.write_nbt(&[0x00]),
        Err(ProtoError::InvalidNbt(_))
    ));
    w.write_optional_nbt(None).unwrap();
    assert_eq!(w.as_slice(), &[0x00]);
    w.write_optional_nbt(Some(SAMPLE_NBT)).unwrap();
    assert_eq!(&w.as_slice()[1..], SAMPLE_NBT);

    let oversized = vec![0x0a; MAX_PACKET_SIZE + 1];
    assert!(matches!(
        Writer::new().write_nbt(&oversized),
        Err(ProtoError::LengthLimit { .. })
    ));
}
