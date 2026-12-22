use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;
use rc_nbt::*;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn sample_tag(id: i32) -> Tag {
    let mut c = Compound::new();
    c.insert("id".into(), Tag::Int(id));
    c.insert("name".into(), Tag::String(format!("chunk #{id}")));
    c.insert(
        "values".into(),
        Tag::LongArray(vec![id as i64, (id as i64) * 31, -7]),
    );
    Tag::Compound(c)
}

fn named_bytes(tag: &Tag) -> Vec<u8> {
    let mut out = Vec::new();
    write_named(&mut out, "", tag).unwrap();
    out
}

fn zlib_bytes(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn gzip_bytes(data: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn pseudo_random(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push((x >> 32) as u8);
    }
    out
}

fn region_coords_from_path(path: &Path) -> (i32, i32) {
    let stem = path.file_stem().unwrap().to_str().unwrap();
    let mut parts = stem.split('.');
    assert_eq!(parts.next(), Some("r"));
    let x = parts.next().unwrap().parse().unwrap();
    let z = parts.next().unwrap().parse().unwrap();
    (x, z)
}

/// Build a synthetic region file from raw compressed payloads.
///
/// Each entry is `(local_x, local_z, codec_byte, compressed_payload, external)`.
fn build_synthetic_region(
    path: &Path,
    entries: &[(usize, usize, u8, Vec<u8>, bool)],
) -> Vec<PathBuf> {
    let (rx, rz) = region_coords_from_path(path);
    let mut header = vec![0u8; 8192];
    let mut body: Vec<u8> = Vec::new();
    let mut next_sector: u32 = 2;
    let mut mcc_paths = Vec::new();

    for (lx, lz, codec, payload, external) in entries {
        let idx = lz * 32 + lx;
        let (record, count): (Vec<u8>, u8) = if *external {
            let gx = rx * 32 + *lx as i32;
            let gz = rz * 32 + *lz as i32;
            let mcc = path.parent().unwrap().join(format!("c.{gx}.{gz}.mcc"));
            fs::write(&mcc, payload).unwrap();
            mcc_paths.push(mcc);
            let mut rec = vec![0u8; SECTOR_BYTES];
            rec[0..4].copy_from_slice(&1i32.to_be_bytes());
            rec[4] = *codec | 0x80;
            (rec, 1)
        } else {
            let sectors = (4 + 1 + payload.len()).div_ceil(SECTOR_BYTES);
            assert!(sectors <= 255, "synthetic inline chunk too large");
            let mut rec = vec![0u8; sectors * SECTOR_BYTES];
            rec[0..4].copy_from_slice(&((1 + payload.len()) as i32).to_be_bytes());
            rec[4] = *codec;
            rec[5..5 + payload.len()].copy_from_slice(payload);
            (rec, sectors as u8)
        };
        let location = (next_sector << 8) | u32::from(count);
        header[idx * 4..idx * 4 + 4].copy_from_slice(&location.to_be_bytes());
        let timestamp = 1_700_000_000u32 + idx as u32;
        let ts_pos = 4096 + idx * 4;
        header[ts_pos..ts_pos + 4].copy_from_slice(&timestamp.to_be_bytes());
        body.extend_from_slice(&record);
        next_sector += u32::from(count);
    }

    let mut file = header;
    file.extend_from_slice(&body);
    fs::write(path, file).unwrap();
    mcc_paths
}

#[test]
fn creates_empty_region_and_enforces_readonly_and_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/r.0.0.mca");
    let mut region = RegionFile::open(&path).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), 8192);
    assert!(!region.has_chunk(0, 0));
    assert_eq!(region.read_chunk(0, 0).unwrap(), None);
    assert_eq!(region.chunks(), Vec::new());
    region.flush().unwrap();

    // Out-of-range coordinates are rejected in every operation.
    for (x, z) in [(32, 0), (0, 32), (32, 32)] {
        assert!(!region.has_chunk(x, z));
        assert!(region.read_chunk(x, z).is_err());
        assert!(region.write_chunk(x, z, &sample_tag(1)).is_err());
        assert!(region.remove_chunk(x, z).is_err());
    }

    // Read-only handles can read and flush but cannot mutate.
    let mut ro = RegionFile::open_readonly(&path).unwrap();
    assert_eq!(ro.read_chunk(0, 0).unwrap(), None);
    ro.flush().unwrap();
    assert!(ro.write_chunk(0, 0, &sample_tag(1)).is_err());
    assert!(ro.remove_chunk(0, 0).is_err());
    assert!(!ro.has_chunk(0, 0));

    // Nonexistent, empty, and truncated files cannot be opened read-only.
    assert!(RegionFile::open_readonly(dir.path().join("r.9.9.mca")).is_err());
    let empty = dir.path().join("r.1.0.mca");
    fs::write(&empty, b"").unwrap();
    assert!(RegionFile::open_readonly(&empty).is_err());
    let short = dir.path().join("r.2.0.mca");
    fs::write(&short, vec![0u8; 100]).unwrap();
    assert!(matches!(
        RegionFile::open_readonly(&short),
        Err(NbtError::Invalid(_))
    ));
    assert!(RegionFile::open(&short).is_err());

    // A zero-byte file opened read/write is initialized as a fresh region.
    let fresh = dir.path().join("r.3.0.mca");
    fs::write(&fresh, b"").unwrap();
    let mut fresh_region = RegionFile::open(&fresh).unwrap();
    assert_eq!(fs::metadata(&fresh).unwrap().len(), 8192);
    fresh_region.write_chunk(0, 0, &sample_tag(5)).unwrap();
    assert_eq!(fresh_region.read_chunk(0, 0).unwrap(), Some(sample_tag(5)));
}

#[test]
fn writes_reads_overwrites_and_removes_chunks_with_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("r.0.0.mca");
    let mut region = RegionFile::open(&path).unwrap();

    let coords = [(0usize, 0usize), (31, 31), (5, 17), (16, 0)];
    for (i, &(x, z)) in coords.iter().enumerate() {
        region.write_chunk(x, z, &sample_tag(i as i32)).unwrap();
    }
    for (i, &(x, z)) in coords.iter().enumerate() {
        assert!(region.has_chunk(x, z));
        assert_eq!(region.read_chunk(x, z).unwrap(), Some(sample_tag(i as i32)));
    }
    assert_eq!(region.chunks(), vec![(0, 0), (16, 0), (5, 17), (31, 31)]);

    // Inspect the on-disk header: location and timestamp for (5, 17).
    let raw = fs::read(&path).unwrap();
    let idx = 17 * 32 + 5;
    let location = u32::from_be_bytes(raw[idx * 4..idx * 4 + 4].try_into().unwrap());
    let offset = location >> 8;
    let count = (location & 0xff) as u8;
    assert!(offset >= 2);
    assert!(count >= 1);
    let timestamp = u32::from_be_bytes(raw[4096 + idx * 4..4096 + idx * 4 + 4].try_into().unwrap());
    assert!(timestamp > 1_600_000_000, "timestamp was {timestamp}");

    // Overwrite one chunk; everything else stays intact.
    region.write_chunk(5, 17, &sample_tag(999)).unwrap();
    assert_eq!(region.read_chunk(5, 17).unwrap(), Some(sample_tag(999)));
    region.flush().unwrap();

    // Reopen read/write and read-only.
    drop(region);
    let mut reopened = RegionFile::open_readonly(&path).unwrap();
    assert_eq!(reopened.read_chunk(5, 17).unwrap(), Some(sample_tag(999)));
    assert_eq!(reopened.read_chunk(31, 31).unwrap(), Some(sample_tag(1)));
    assert_eq!(reopened.chunks(), vec![(0, 0), (16, 0), (5, 17), (31, 31)]);
    drop(reopened);

    let mut region = RegionFile::open(&path).unwrap();
    region.remove_chunk(5, 17).unwrap();
    region.remove_chunk(5, 17).unwrap(); // removing a missing chunk is a no-op
    assert!(!region.has_chunk(5, 17));
    assert_eq!(region.read_chunk(5, 17).unwrap(), None);
    assert_eq!(region.read_chunk(0, 0).unwrap(), Some(sample_tag(0)));
    assert_eq!(region.read_chunk(16, 0).unwrap(), Some(sample_tag(3)));
    assert_eq!(region.read_chunk(31, 31).unwrap(), Some(sample_tag(1)));
    drop(region);

    let reopened = RegionFile::open_readonly(&path).unwrap();
    assert!(!reopened.has_chunk(5, 17));
    assert_eq!(reopened.chunks(), vec![(0, 0), (16, 0), (31, 31)]);
}

#[test]
fn large_overwrites_grow_the_file_and_freed_sectors_are_reused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("r.0.0.mca");
    let mut region = RegionFile::open(&path).unwrap();

    region.write_chunk(0, 0, &sample_tag(1)).unwrap();
    region.write_chunk(1, 0, &sample_tag(2)).unwrap();
    let size_small = fs::metadata(&path).unwrap().len();

    let big_a = Tag::ByteArray(pseudo_random(40_000, 11));
    region.write_chunk(0, 0, &big_a).unwrap();
    assert_eq!(region.read_chunk(0, 0).unwrap().as_ref(), Some(&big_a));
    assert_eq!(region.read_chunk(1, 0).unwrap(), Some(sample_tag(2)));
    let size_big = fs::metadata(&path).unwrap().len();
    assert!(size_big >= size_small + 40_000);

    // Overwrite with an even bigger payload, then shrink back to a tiny tag.
    let big_b = Tag::ByteArray(pseudo_random(95_000, 12));
    region.write_chunk(0, 0, &big_b).unwrap();
    assert_eq!(region.read_chunk(0, 0).unwrap().as_ref(), Some(&big_b));
    assert_eq!(region.read_chunk(1, 0).unwrap(), Some(sample_tag(2)));
    let size_bigger = fs::metadata(&path).unwrap().len();
    assert!(size_bigger > size_big);

    region.write_chunk(0, 0, &sample_tag(3)).unwrap();
    assert_eq!(region.read_chunk(0, 0).unwrap(), Some(sample_tag(3)));
    assert_eq!(region.read_chunk(1, 0).unwrap(), Some(sample_tag(2)));

    // Remove a large chunk and write another large chunk: the freed sectors
    // should be reused instead of growing the file.
    region.write_chunk(0, 0, &big_a).unwrap();
    let size_with_big = fs::metadata(&path).unwrap().len();
    region.remove_chunk(0, 0).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), size_with_big);
    let big_c = Tag::ByteArray(pseudo_random(40_000, 13));
    region.write_chunk(2, 0, &big_c).unwrap();
    assert_eq!(region.read_chunk(2, 0).unwrap().as_ref(), Some(&big_c));
    assert_eq!(region.read_chunk(1, 0).unwrap(), Some(sample_tag(2)));
    assert_eq!(
        fs::metadata(&path).unwrap().len(),
        size_with_big,
        "freed sectors of the removed chunk should be reused"
    );

    // Reopen and verify the final state survived all moves.
    drop(region);
    let mut ro = RegionFile::open_readonly(&path).unwrap();
    assert_eq!(ro.read_chunk(0, 0).unwrap(), None);
    assert_eq!(ro.read_chunk(1, 0).unwrap(), Some(sample_tag(2)));
    assert_eq!(ro.read_chunk(2, 0).unwrap().as_ref(), Some(&big_c));
}

#[test]
fn more_than_one_hundred_chunks_round_trip_across_all_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("r.0.0.mca");
    let mut region = RegionFile::open(&path).unwrap();

    // Fill the full 32x32 table: 1024 chunks, more than the required 100+.
    let mut expected = Vec::with_capacity(1024);
    for z in 0..32 {
        for x in 0..32 {
            let mut c = Compound::new();
            c.insert("x".into(), Tag::Int(x as i32));
            c.insert("z".into(), Tag::Int(z as i32));
            c.insert("v".into(), Tag::Int((x * 32 + z) as i32));
            c.insert("s".into(), Tag::String(format!("c.{x}.{z}")));
            let tag = Tag::Compound(c);
            region.write_chunk(x, z, &tag).unwrap();
            expected.push((x, z, tag));
        }
    }
    region.flush().unwrap();
    assert_eq!(region.chunks().len(), 1024);
    drop(region);

    let mut ro = RegionFile::open_readonly(&path).unwrap();
    assert_eq!(ro.chunks().len(), 1024);
    for (x, z, tag) in &expected {
        assert!(ro.has_chunk(*x, *z));
        assert_eq!(ro.read_chunk(*x, *z).unwrap().as_ref(), Some(tag));
    }

    // Every header slot is populated and points inside the file.
    let file_len = fs::metadata(&path).unwrap().len();
    for z in 0..32usize {
        for x in 0..32usize {
            assert!(ro.chunks().contains(&(x, z)));
        }
    }
    assert!(file_len >= 8192 + 1024 * 4096);
}

#[test]
fn reads_synthetic_gzip_uncompressed_and_external_chunks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("r.0.0.mca");
    let inline_tag = sample_tag(10);
    let gzip_tag = sample_tag(11);
    let external_tag = sample_tag(12);
    let raw_tag = sample_tag(13);

    let gzip_payload = gzip_bytes(&named_bytes(&gzip_tag));
    let zlib_payload = zlib_bytes(&named_bytes(&inline_tag));
    let external_payload = zlib_bytes(&named_bytes(&external_tag));
    let raw_payload = named_bytes(&raw_tag);

    let mcc_paths = build_synthetic_region(
        &path,
        &[
            (0, 0, COMPRESSION_ZLIB, zlib_payload, false),
            (1, 0, COMPRESSION_GZIP, gzip_payload, false),
            (2, 0, COMPRESSION_NONE, raw_payload, false),
            (3, 0, COMPRESSION_ZLIB, external_payload, true),
        ],
    );
    assert_eq!(mcc_paths.len(), 1);
    assert!(mcc_paths[0].exists());
    assert_eq!(mcc_paths[0].file_name().unwrap(), "c.3.0.mcc");

    let mut ro = RegionFile::open_readonly(&path).unwrap();
    assert_eq!(ro.read_chunk(0, 0).unwrap().as_ref(), Some(&inline_tag));
    assert_eq!(ro.read_chunk(1, 0).unwrap(), Some(gzip_tag));
    assert_eq!(ro.read_chunk(2, 0).unwrap(), Some(raw_tag));
    assert_eq!(ro.read_chunk(3, 0).unwrap(), Some(external_tag));

    // Deleting the external payload makes that chunk unreadable, not silent.
    fs::remove_file(&mcc_paths[0]).unwrap();
    let err = ro.read_chunk(3, 0).unwrap_err();
    assert!(matches!(err, NbtError::Invalid(_)), "got {err:?}");
    assert!(err.to_string().contains("missing"), "{err}");
    // Other chunks are unaffected.
    assert_eq!(ro.read_chunk(0, 0).unwrap().as_ref(), Some(&inline_tag));
}

#[test]
fn reads_external_chunk_with_negative_region_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    // Region (-1, 2), local chunk (31, 31) -> global chunk (-1, 95).
    let path = dir.path().join("r.-1.2.mca");
    let tag = sample_tag(77);
    let payload = zlib_bytes(&named_bytes(&tag));
    let mcc = build_synthetic_region(&path, &[(31, 31, COMPRESSION_ZLIB, payload, true)]);
    assert_eq!(mcc.len(), 1);
    assert_eq!(mcc[0].file_name().unwrap(), "c.-1.95.mcc");
    assert!(mcc[0].exists());

    let mut ro = RegionFile::open_readonly(&path).unwrap();
    assert_eq!(ro.read_chunk(31, 31).unwrap(), Some(tag));
}

#[test]
fn oversized_writes_use_external_mcc_and_clean_it_up() {
    let dir = tempfile::tempdir().unwrap();
    // Region (3, -2), local chunk (4, 5) -> global chunk (100, -59).
    let path = dir.path().join("r.3.-2.mca");
    let mcc_path = dir.path().join("c.100.-59.mcc");
    let mut region = RegionFile::open(&path).unwrap();

    // 1.3 MB of pseudo-random bytes does not compress below the 255-sector
    // inline limit, so the writer must pick external storage.
    let big = Tag::ByteArray(pseudo_random(1_300_000, 42));
    region.write_chunk(4, 5, &big).unwrap();
    assert!(mcc_path.exists(), "external .mcc was not created");
    assert!(
        fs::metadata(&path).unwrap().len() < 64 * 1024,
        "region file should contain only header plus a one-sector stub"
    );
    assert_eq!(region.read_chunk(4, 5).unwrap(), Some(big.clone()));

    // The region entry is a stub: offset >= 2, count 1, length 1, type 0x82.
    let raw = fs::read(&path).unwrap();
    let idx = 5 * 32 + 4;
    let location = u32::from_be_bytes(raw[idx * 4..idx * 4 + 4].try_into().unwrap());
    assert_eq!(location & 0xff, 1);
    let offset = (location >> 8) as usize;
    let start = offset * SECTOR_BYTES;
    let length = i32::from_be_bytes(raw[start..start + 4].try_into().unwrap());
    assert_eq!(length, 1);
    assert_eq!(raw[start + 4], COMPRESSION_ZLIB | 0x80);
    // The .mcc file is the raw compressed payload (not the uncompressed NBT).
    assert!(fs::metadata(&mcc_path).unwrap().len() > 1_000_000);

    // Read-only reopen works for external chunks.
    {
        let mut ro = RegionFile::open_readonly(&path).unwrap();
        assert_eq!(ro.read_chunk(4, 5).unwrap(), Some(big.clone()));
    }

    // Overwriting with a small chunk moves it inline and deletes the .mcc.
    let small = sample_tag(7);
    region.write_chunk(4, 5, &small).unwrap();
    assert!(!mcc_path.exists(), "stale .mcc should be removed");
    assert_eq!(region.read_chunk(4, 5).unwrap(), Some(small.clone()));
    {
        let mut ro = RegionFile::open_readonly(&path).unwrap();
        assert_eq!(ro.read_chunk(4, 5).unwrap(), Some(small));
    }

    // Write external again, then remove the chunk: both stub and .mcc go away.
    region.write_chunk(4, 5, &big).unwrap();
    assert!(mcc_path.exists());
    region.remove_chunk(4, 5).unwrap();
    assert!(!mcc_path.exists(), "remove_chunk should delete the .mcc");
    assert!(!region.has_chunk(4, 5));
    assert_eq!(region.read_chunk(4, 5).unwrap(), None);
    region.flush().unwrap();
    drop(region);

    let mut ro = RegionFile::open_readonly(&path).unwrap();
    assert_eq!(ro.read_chunk(4, 5).unwrap(), None);
    assert!(ro.chunks().is_empty());
}

#[test]
fn corrupt_entries_and_truncated_files_are_reported() {
    let dir = tempfile::tempdir().unwrap();

    // Location entry points at sector 1 (inside the header) -> invalid offset.
    let bad_offset = dir.path().join("r.0.0.mca");
    let mut raw = vec![0u8; 8192];
    raw[0..4].copy_from_slice(&((1u32 << 8) | 1).to_be_bytes());
    fs::write(&bad_offset, raw).unwrap();
    let mut region = RegionFile::open_readonly(&bad_offset).unwrap();
    assert!(matches!(region.read_chunk(0, 0), Err(NbtError::Invalid(_))));

    // Location entry has nonzero offset but zero sector count.
    let zero_count = dir.path().join("r.1.0.mca");
    let mut raw = vec![0u8; 8192];
    raw[0..4].copy_from_slice(&(2u32 << 8).to_be_bytes());
    fs::write(&zero_count, raw).unwrap();
    let mut region = RegionFile::open_readonly(&zero_count).unwrap();
    assert!(matches!(region.read_chunk(0, 0), Err(NbtError::Invalid(_))));

    // Location entry points past the end of the file.
    let past_end = dir.path().join("r.2.0.mca");
    let mut raw = vec![0u8; 8192];
    raw[0..4].copy_from_slice(&((2u32 << 8) | 1).to_be_bytes());
    fs::write(&past_end, raw).unwrap();
    let mut region = RegionFile::open_readonly(&past_end).unwrap();
    assert!(matches!(region.read_chunk(0, 0), Err(NbtError::Invalid(_))));

    // Record length larger than the allocated sector count and file.
    let too_long = dir.path().join("r.3.0.mca");
    let mut raw = vec![0u8; 8192];
    raw[0..4].copy_from_slice(&((2u32 << 8) | 1).to_be_bytes());
    raw.extend_from_slice(&1_000_000i32.to_be_bytes());
    raw.push(COMPRESSION_ZLIB);
    raw.resize(8192 + SECTOR_BYTES, 0);
    fs::write(&too_long, raw).unwrap();
    let mut region = RegionFile::open_readonly(&too_long).unwrap();
    assert!(matches!(region.read_chunk(0, 0), Err(NbtError::Invalid(_))));

    // Unsupported compression id.
    let bad_codec = dir.path().join("r.4.0.mca");
    let payload = zlib_bytes(&named_bytes(&sample_tag(1)));
    build_synthetic_region(&bad_codec, &[(0, 0, 9, payload, false)]);
    let mut region = RegionFile::open_readonly(&bad_codec).unwrap();
    let err = region.read_chunk(0, 0).unwrap_err();
    assert!(matches!(err, NbtError::Invalid(_)), "got {err:?}");
    assert!(err.to_string().contains("compression"), "{err}");

    // Corrupt zlib payload.
    let bad_zlib = dir.path().join("r.5.0.mca");
    build_synthetic_region(
        &bad_zlib,
        &[(0, 0, COMPRESSION_ZLIB, b"not zlib".to_vec(), false)],
    );
    let mut region = RegionFile::open_readonly(&bad_zlib).unwrap();
    assert!(matches!(region.read_chunk(0, 0), Err(NbtError::Invalid(_))));

    // Valid zlib stream whose payload is not NBT.
    let not_nbt = dir.path().join("r.6.0.mca");
    build_synthetic_region(
        &not_nbt,
        &[(0, 0, COMPRESSION_ZLIB, zlib_bytes(b"plain text"), false)],
    );
    let mut region = RegionFile::open_readonly(&not_nbt).unwrap();
    assert!(matches!(region.read_chunk(0, 0), Err(NbtError::Invalid(_))));

    // Payload with trailing bytes after the NBT root is rejected.
    let trailing = dir.path().join("r.7.0.mca");
    let mut trailing_nbt = named_bytes(&sample_tag(1));
    trailing_nbt.push(0x00);
    build_synthetic_region(
        &trailing,
        &[(0, 0, COMPRESSION_ZLIB, zlib_bytes(&trailing_nbt), false)],
    );
    let mut region = RegionFile::open_readonly(&trailing).unwrap();
    assert!(matches!(region.read_chunk(0, 0), Err(NbtError::Invalid(_))));

    // Truncated header.
    let truncated = dir.path().join("r.8.0.mca");
    fs::write(&truncated, vec![0u8; 8191]).unwrap();
    assert!(matches!(
        RegionFile::open_readonly(&truncated),
        Err(NbtError::Invalid(_))
    ));
}

#[test]
fn external_write_requires_standard_region_filename() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("not-a-region.mca");
    let mut region = RegionFile::open(&path).unwrap();
    let big = Tag::ByteArray(pseudo_random(1_300_000, 5));
    let err = region.write_chunk(0, 0, &big).unwrap_err();
    assert!(matches!(err, NbtError::Other(_)), "got {err:?}");
    assert!(err.to_string().contains("r.<x>.<z>.mca"), "{err}");
}
