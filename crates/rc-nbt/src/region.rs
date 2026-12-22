//! Anvil `.mca` region files.
//!
//! Layout used by Minecraft 1.8.9:
//!
//! * Sector size is 4096 bytes. The first two sectors are the 8 KiB header:
//!   1024 big-endian location entries (24-bit sector offset, 8-bit sector
//!   count) followed by 1024 big-endian timestamps.
//! * Each inline chunk record starts with a big-endian `i32` length (counting
//!   the compression byte and payload, not the padding), one compression byte
//!   (1 = gzip, 2 = zlib, 3 = uncompressed), then the payload, padded to whole
//!   sectors.
//! * A chunk whose compressed record needs more than 255 sectors is stored in
//!   `c.<globalX>.<globalZ>.mcc` beside the region file. The region entry is a
//!   one-sector stub with length 1 and compression byte `2 | 0x80`. The `.mcc`
//!   file contains only the compressed payload for codec `2`.
//!
//! Local chunk coordinates are 0..32 in both axes. The region file name is
//! `r.<regionX>.<regionZ>.mca`; `.mcc` names are computed from it.

use crate::codec::{compress_zlib, decompress_chunk, encode_named_chunk, parse_named_exact};
use crate::error::{NbtError, Result};
use crate::tag::Tag;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Size of one Anvil sector.
pub const SECTOR_BYTES: usize = 4096;
/// Compression id for gzip (read support; new writes use zlib).
pub const COMPRESSION_GZIP: u8 = 1;
/// Compression id for zlib (used for all new writes).
pub const COMPRESSION_ZLIB: u8 = 2;
/// Compression id for uncompressed chunk data (read support).
pub const COMPRESSION_NONE: u8 = 3;

const HEADER_BYTES: usize = 2 * SECTOR_BYTES;
const CHUNK_SLOTS: usize = 32 * 32;
const MAX_SECTORS_PER_CHUNK: usize = 255;
const EXTERNAL_FLAG: u8 = 0x80;

static MCC_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// An Anvil region file with its location and timestamp tables kept in memory.
#[derive(Debug)]
pub struct RegionFile {
    path: PathBuf,
    file: File,
    readonly: bool,
    locations: [u32; CHUNK_SLOTS],
    timestamps: [u32; CHUNK_SLOTS],
    dirty: bool,
}

impl RegionFile {
    /// Open or create a read/write region file.
    ///
    /// Parent directories are created. A missing or zero-byte file becomes a
    /// new empty region with a zeroed 8 KiB header.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        let mut region = Self::from_file(path, file, false)?;
        if region.file.metadata()?.len() == 0 {
            // from_file leaves a brand-new empty file alone; write the header.
            region.locations = [0; CHUNK_SLOTS];
            region.timestamps = [0; CHUNK_SLOTS];
            region.write_header()?;
            region.file.flush()?;
        }
        Ok(region)
    }

    /// Open an existing region file without modifying it.
    ///
    /// Read methods work normally. Any write or remove call returns an error.
    pub fn open_readonly(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path)?;
        Self::from_file(path, file, true)
    }

    fn from_file(path: PathBuf, mut file: File, readonly: bool) -> Result<Self> {
        let len = file.metadata()?.len();
        let (locations, timestamps) = if len == 0 {
            if readonly {
                return Err(NbtError::Invalid(format!(
                    "region file {} is empty (no 8 KiB header)",
                    path.display()
                )));
            }
            ([0u32; CHUNK_SLOTS], [0u32; CHUNK_SLOTS])
        } else {
            if len < HEADER_BYTES as u64 {
                return Err(NbtError::Invalid(format!(
                    "region file {} is truncated: {len} bytes, need an {HEADER_BYTES}-byte header",
                    path.display()
                )));
            }
            file.seek(SeekFrom::Start(0))?;
            let mut header = [0u8; HEADER_BYTES];
            file.read_exact(&mut header).map_err(|err| {
                NbtError::Invalid(format!(
                    "failed to read region header {}: {err}",
                    path.display()
                ))
            })?;
            parse_header(&header)
        };
        Ok(Self {
            path,
            file,
            readonly,
            locations,
            timestamps,
            dirty: false,
        })
    }

    fn ensure_writable(&self) -> Result<()> {
        if self.readonly {
            Err(NbtError::Other(format!(
                "region file {} is opened read-only",
                self.path.display()
            )))
        } else {
            Ok(())
        }
    }

    /// True if the location table contains a valid entry for this chunk.
    pub fn has_chunk(&self, local_chunk_x: usize, local_chunk_z: usize) -> bool {
        let Some(index) = chunk_index(local_chunk_x, local_chunk_z) else {
            return false;
        };
        let (offset, count) = split_location(self.locations[index]);
        offset >= 2 && count > 0
    }

    /// Read and decompress one chunk. Coordinates are 0..32 inside the region.
    pub fn read_chunk(
        &mut self,
        local_chunk_x: usize,
        local_chunk_z: usize,
    ) -> Result<Option<Tag>> {
        let index = chunk_index(local_chunk_x, local_chunk_z)
            .ok_or_else(|| out_of_range(local_chunk_x, local_chunk_z))?;
        let location = self.locations[index];
        if location == 0 {
            return Ok(None);
        }
        let (offset, count) = split_location(location);
        if offset < 2 {
            return Err(NbtError::Invalid(format!(
                "chunk ({local_chunk_x},{local_chunk_z}) has invalid sector offset {offset}"
            )));
        }
        if count == 0 {
            return Err(NbtError::Invalid(format!(
                "chunk ({local_chunk_x},{local_chunk_z}) has zero sector length"
            )));
        }
        let start = offset as u64 * SECTOR_BYTES as u64;
        let file_len = self.file.metadata()?.len();
        if start.saturating_add(5) > file_len {
            return Err(NbtError::Invalid(format!(
                "chunk ({local_chunk_x},{local_chunk_z}) record at sector {offset} lies outside the region file"
            )));
        }

        self.file.seek(SeekFrom::Start(start))?;
        let mut head = [0u8; 5];
        self.file.read_exact(&mut head).map_err(|err| {
            NbtError::Invalid(format!(
                "truncated header for chunk ({local_chunk_x},{local_chunk_z}): {err}"
            ))
        })?;
        let length = i32::from_be_bytes([head[0], head[1], head[2], head[3]]);
        if length < 1 {
            return Err(NbtError::Invalid(format!(
                "chunk ({local_chunk_x},{local_chunk_z}) has invalid record length {length}"
            )));
        }
        let stored_type = head[4];
        let external = stored_type & EXTERNAL_FLAG != 0;
        let codec = stored_type & !EXTERNAL_FLAG;

        let compressed = if external {
            let mcc_path = self.external_path(local_chunk_x, local_chunk_z)?;
            fs::read(&mcc_path).map_err(|err| {
                if err.kind() == std::io::ErrorKind::NotFound {
                    NbtError::Invalid(format!(
                        "chunk ({local_chunk_x},{local_chunk_z}) is stored externally but {} is missing",
                        mcc_path.display()
                    ))
                } else {
                    NbtError::Io(err)
                }
            })?
        } else {
            let payload_len = (length - 1) as usize;
            let capacity = count as usize * SECTOR_BYTES - 4 - 1;
            if payload_len > capacity {
                return Err(NbtError::Invalid(format!(
                    "chunk ({local_chunk_x},{local_chunk_z}) record length {length} exceeds its {count}-sector allocation"
                )));
            }
            let end = start + 5 + payload_len as u64;
            if end > file_len {
                return Err(NbtError::Invalid(format!(
                    "chunk ({local_chunk_x},{local_chunk_z}) payload extends past the end of the region file"
                )));
            }
            let mut payload = vec![0u8; payload_len];
            self.file.read_exact(&mut payload).map_err(|err| {
                NbtError::Invalid(format!(
                    "truncated payload for chunk ({local_chunk_x},{local_chunk_z}): {err}"
                ))
            })?;
            payload
        };

        let decompressed = decompress_chunk(codec, &compressed)?;
        let (_, tag) = parse_named_exact(&decompressed).map_err(|err| match err {
            NbtError::Invalid(message) => NbtError::Invalid(format!(
                "chunk ({local_chunk_x},{local_chunk_z}) NBT: {message}"
            )),
            other => other,
        })?;
        Ok(Some(tag))
    }

    /// Compress and write one chunk. Coordinates are 0..32 inside the region.
    ///
    /// The header and data are written immediately so reopening the file sees
    /// the new chunk. Call [`RegionFile::flush`] to also sync to disk.
    pub fn write_chunk(
        &mut self,
        local_chunk_x: usize,
        local_chunk_z: usize,
        tag: &Tag,
    ) -> Result<()> {
        self.ensure_writable()?;
        let index = chunk_index(local_chunk_x, local_chunk_z)
            .ok_or_else(|| out_of_range(local_chunk_x, local_chunk_z))?;

        // Capture whether the previous entry was external before changing the
        // location table, so we can remove the stale .mcc after an inline write.
        let old_external = self.entry_is_external(index);
        let old_had_entry = self.locations[index] != 0;

        let nbt = encode_named_chunk(tag)?;
        let compressed = compress_zlib(&nbt)?;
        let record_bytes = 4usize
            .checked_add(1)
            .and_then(|n| n.checked_add(compressed.len()))
            .ok_or_else(|| NbtError::Invalid("chunk payload size overflow".into()))?;
        let sectors_needed = record_bytes.div_ceil(SECTOR_BYTES);

        if sectors_needed > MAX_SECTORS_PER_CHUNK {
            // External chunk: payload lives in c.<gx>.<gz>.mcc, the region file
            // keeps a one-sector stub (length 1, compression = zlib | 0x80).
            let mcc_path = self.external_path(local_chunk_x, local_chunk_z)?;
            write_atomic_file(&mcc_path, &compressed)?;

            let offset = self.allocate_sectors(1, index)?;
            let mut stub = [0u8; SECTOR_BYTES];
            stub[0..4].copy_from_slice(&1i32.to_be_bytes());
            stub[4] = COMPRESSION_ZLIB | EXTERNAL_FLAG;
            self.write_record(offset, &stub)?;

            self.locations[index] = pack_location(offset, 1)?;
            self.timestamps[index] = now_timestamp();
            self.write_header()?;
            self.file.flush()?;
            // If the old entry was inline its sectors are now free; if it was
            // external the .mcc was atomically replaced above.
        } else {
            let count = u8::try_from(sectors_needed)
                .map_err(|_| NbtError::Invalid("chunk sector count overflow".into()))?;
            let offset = self.allocate_sectors(sectors_needed, index)?;
            let mut record = vec![0u8; sectors_needed * SECTOR_BYTES];
            let length = i32::try_from(1 + compressed.len())
                .map_err(|_| NbtError::Invalid("chunk payload length overflow".into()))?;
            record[0..4].copy_from_slice(&length.to_be_bytes());
            record[4] = COMPRESSION_ZLIB;
            record[5..5 + compressed.len()].copy_from_slice(&compressed);
            self.write_record(offset, &record)?;

            self.locations[index] = pack_location(offset, count)?;
            self.timestamps[index] = now_timestamp();
            self.write_header()?;
            self.file.flush()?;

            if old_had_entry && old_external {
                let mcc_path = self.external_path(local_chunk_x, local_chunk_z)?;
                match fs::remove_file(&mcc_path) {
                    Ok(()) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(NbtError::Io(err)),
                }
            }
        }
        Ok(())
    }

    /// Remove a chunk from the location table and free its sectors.
    ///
    /// Any external `.mcc` file belonging to the chunk is deleted as well.
    pub fn remove_chunk(&mut self, local_chunk_x: usize, local_chunk_z: usize) -> Result<()> {
        self.ensure_writable()?;
        let index = chunk_index(local_chunk_x, local_chunk_z)
            .ok_or_else(|| out_of_range(local_chunk_x, local_chunk_z))?;
        if self.locations[index] == 0 {
            return Ok(());
        }
        let external = self.entry_is_external(index);
        self.locations[index] = 0;
        self.timestamps[index] = 0;
        self.write_header()?;
        self.file.flush()?;
        if external {
            let mcc_path = self.external_path(local_chunk_x, local_chunk_z)?;
            match fs::remove_file(&mcc_path) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(NbtError::Io(err)),
            }
        }
        Ok(())
    }

    /// List existing local chunk coordinates in row-major order.
    pub fn chunks(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for z in 0..32 {
            for x in 0..32 {
                let index = z * 32 + x;
                let (offset, count) = split_location(self.locations[index]);
                if offset >= 2 && count > 0 {
                    out.push((x, z));
                }
            }
        }
        out
    }

    /// Flush the header and sync the region file to disk.
    pub fn flush(&mut self) -> Result<()> {
        if !self.readonly && self.dirty {
            self.write_header()?;
        }
        self.file.flush()?;
        if !self.readonly {
            self.file.sync_data()?;
        }
        Ok(())
    }

    /// Path of the external `.mcc` file for a local chunk coordinate.
    ///
    /// The region file must be named `r.<regionX>.<regionZ>.mca`.
    fn external_path(&self, local_chunk_x: usize, local_chunk_z: usize) -> Result<PathBuf> {
        let (region_x, region_z) = parse_region_coords(&self.path).ok_or_else(|| {
            NbtError::Other(format!(
                "cannot derive external chunk file name: region file {} is not named r.<x>.<z>.mca",
                self.path.display()
            ))
        })?;
        let global_x = region_x
            .checked_mul(32)
            .and_then(|base| base.checked_add(local_chunk_x as i32))
            .ok_or_else(|| NbtError::Other("global chunk X overflow".into()))?;
        let global_z = region_z
            .checked_mul(32)
            .and_then(|base| base.checked_add(local_chunk_z as i32))
            .ok_or_else(|| NbtError::Other("global chunk Z overflow".into()))?;
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        Ok(parent.join(format!("c.{global_x}.{global_z}.mcc")))
    }

    /// Best-effort detection of an external stub for an existing entry.
    fn entry_is_external(&mut self, index: usize) -> bool {
        let location = self.locations[index];
        if location == 0 {
            return false;
        }
        let (offset, count) = split_location(location);
        if offset < 2 || count == 0 {
            return false;
        }
        let start = offset as u64 * SECTOR_BYTES as u64;
        if self.file.seek(SeekFrom::Start(start + 4)).is_err() {
            return false;
        }
        let mut compression = [0u8; 1];
        match self.file.read_exact(&mut compression) {
            Ok(()) => compression[0] & EXTERNAL_FLAG != 0,
            Err(_) => false,
        }
    }

    /// Find a contiguous run of `sectors` free sectors, excluding the sectors
    /// currently owned by `exclude_index` (the entry being replaced).
    fn allocate_sectors(&mut self, sectors: usize, exclude_index: usize) -> Result<u32> {
        if sectors == 0 || sectors > MAX_SECTORS_PER_CHUNK {
            return Err(NbtError::Invalid(format!(
                "invalid sector allocation request: {sectors}"
            )));
        }
        let file_len = self.file.metadata()?.len();
        let file_sectors = usize::try_from(file_len.div_ceil(SECTOR_BYTES as u64))
            .map_err(|_| NbtError::Other("region file size overflow".into()))?;
        let table_sectors = file_sectors.max(2);
        let mut occupied = vec![false; table_sectors];
        occupied[0] = true;
        occupied[1] = true;

        for (idx, &location) in self.locations.iter().enumerate() {
            if idx == exclude_index || location == 0 {
                continue;
            }
            let (offset, count) = split_location(location);
            if offset < 2 || count == 0 {
                continue;
            }
            let start = offset as usize;
            let end = start.saturating_add(count as usize);
            for slot in occupied
                .iter_mut()
                .take(end.min(table_sectors))
                .skip(start.min(table_sectors))
            {
                *slot = true;
            }
        }

        let mut run_start = 2usize;
        let mut run_len = 0usize;
        for (sector, used) in occupied.iter().enumerate().skip(2) {
            if *used {
                run_len = 0;
                run_start = sector + 1;
            } else {
                run_len += 1;
                if run_len == sectors {
                    return pack_offset(run_start);
                }
            }
        }

        // No existing run fits: append after the current last sector.
        let append = table_sectors.max(run_start).max(2);
        pack_offset(append)
    }

    fn write_record(&mut self, offset: u32, bytes: &[u8]) -> Result<()> {
        debug_assert_eq!(bytes.len() % SECTOR_BYTES, 0);
        self.file
            .seek(SeekFrom::Start(offset as u64 * SECTOR_BYTES as u64))?;
        self.file.write_all(bytes)?;
        Ok(())
    }

    fn write_header(&mut self) -> Result<()> {
        if self.readonly {
            return Err(NbtError::Other(format!(
                "region file {} is opened read-only",
                self.path.display()
            )));
        }
        let header = self.encode_header();
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header)?;
        self.dirty = false;
        Ok(())
    }

    fn encode_header(&self) -> [u8; HEADER_BYTES] {
        let mut header = [0u8; HEADER_BYTES];
        for (i, &location) in self.locations.iter().enumerate() {
            let pos = i * 4;
            header[pos..pos + 4].copy_from_slice(&location.to_be_bytes());
        }
        for (i, &timestamp) in self.timestamps.iter().enumerate() {
            let pos = SECTOR_BYTES + i * 4;
            header[pos..pos + 4].copy_from_slice(&timestamp.to_be_bytes());
        }
        header
    }
}

fn chunk_index(x: usize, z: usize) -> Option<usize> {
    if x < 32 && z < 32 {
        Some(z * 32 + x)
    } else {
        None
    }
}

fn out_of_range(x: usize, z: usize) -> NbtError {
    NbtError::Invalid(format!(
        "local chunk coordinates ({x},{z}) are out of range; expected 0..32"
    ))
}

fn split_location(location: u32) -> (u32, u8) {
    (location >> 8, (location & 0xff) as u8)
}

fn pack_location(offset: u32, count: u8) -> Result<u32> {
    if offset < 2 {
        return Err(NbtError::Other(format!(
            "invalid region sector offset {offset}"
        )));
    }
    if offset > 0x00ff_ffff {
        return Err(NbtError::Other(format!(
            "region file needs sector offset {offset}, which exceeds the 24-bit Anvil limit"
        )));
    }
    Ok((offset << 8) | u32::from(count))
}

fn pack_offset(offset: usize) -> Result<u32> {
    if offset > 0x00ff_ffff {
        return Err(NbtError::Other(format!(
            "region file needs sector offset {offset}, which exceeds the 24-bit Anvil limit"
        )));
    }
    Ok(offset as u32)
}

fn parse_header(header: &[u8; HEADER_BYTES]) -> ([u32; CHUNK_SLOTS], [u32; CHUNK_SLOTS]) {
    let mut locations = [0u32; CHUNK_SLOTS];
    let mut timestamps = [0u32; CHUNK_SLOTS];
    for (i, slot) in locations.iter_mut().enumerate() {
        let pos = i * 4;
        *slot = u32::from_be_bytes([
            header[pos],
            header[pos + 1],
            header[pos + 2],
            header[pos + 3],
        ]);
    }
    for (i, slot) in timestamps.iter_mut().enumerate() {
        let pos = SECTOR_BYTES + i * 4;
        *slot = u32::from_be_bytes([
            header[pos],
            header[pos + 1],
            header[pos + 2],
            header[pos + 3],
        ]);
    }
    (locations, timestamps)
}

fn parse_region_coords(path: &Path) -> Option<(i32, i32)> {
    let stem = path.file_stem()?.to_str()?;
    let mut parts = stem.split('.');
    if parts.next()? != "r" {
        return None;
    }
    let x = parts.next()?.parse::<i32>().ok()?;
    let z = parts.next()?.parse::<i32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((x, z))
}

fn now_timestamp() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

/// Write bytes to a file atomically using a sibling temporary file and rename.
fn write_atomic_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .ok_or_else(|| NbtError::Other(format!("path has no file name: {}", path.display())))?;
    let seq = MCC_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_path = parent.join(format!(
        ".{}.{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        seq
    ));
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}
