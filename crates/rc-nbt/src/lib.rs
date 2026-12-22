//! Named Binary Tag (NBT) and Anvil region file support.
//!
//! The public API in this file is the workspace contract used by `rc-world`,
//! `rc-game`, `rc-proto` and `rc-server`. Implementations and extra helpers may
//! be added, but existing signatures must stay compatible.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

pub type Compound = BTreeMap<String, Tag>;

pub type Result<T> = std::result::Result<T, NbtError>;

#[derive(Debug, thiserror::Error)]
pub enum NbtError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid NBT: {0}")]
    Invalid(String),
    #[error("NBT error: {0}")]
    Other(String),
}

/// One NBT tag payload. The root name lives outside this value.
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Tag>),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Tag {
    pub fn compound() -> Self {
        Tag::Compound(Compound::new())
    }

    pub fn get(&self, key: &str) -> Option<&Tag> {
        match self {
            Tag::Compound(map) => map.get(key),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        match self {
            Tag::Compound(map) => map.get_mut(key),
            _ => None,
        }
    }

    pub fn insert(&mut self, key: impl Into<String>, value: Tag) -> Option<Tag> {
        match self {
            Tag::Compound(map) => map.insert(key.into(), value),
            _ => None,
        }
    }

    pub fn as_byte(&self) -> Option<i8> {
        if let Tag::Byte(v) = self { Some(*v) } else { None }
    }

    pub fn as_short(&self) -> Option<i16> {
        if let Tag::Short(v) = self { Some(*v) } else { None }
    }

    pub fn as_int(&self) -> Option<i32> {
        if let Tag::Int(v) = self { Some(*v) } else { None }
    }

    pub fn as_long(&self) -> Option<i64> {
        if let Tag::Long(v) = self { Some(*v) } else { None }
    }

    pub fn as_float(&self) -> Option<f32> {
        if let Tag::Float(v) = self { Some(*v) } else { None }
    }

    pub fn as_double(&self) -> Option<f64> {
        if let Tag::Double(v) = self { Some(*v) } else { None }
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Tag::String(v) = self { Some(v) } else { None }
    }

    pub fn as_compound(&self) -> Option<&Compound> {
        if let Tag::Compound(v) = self { Some(v) } else { None }
    }

    pub fn as_list(&self) -> Option<&[Tag]> {
        if let Tag::List(v) = self { Some(v) } else { None }
    }
}

/// Read a named root tag from uncompressed NBT data.
pub fn read_named<R: Read>(_reader: &mut R) -> Result<(String, Tag)> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

/// Write a named root tag as uncompressed NBT data.
pub fn write_named<W: Write>(_writer: &mut W, _name: &str, _tag: &Tag) -> Result<()> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

/// Read the unnamed network-NBT root used by protocol 47 item stacks.
pub fn read_network<R: Read>(_reader: &mut R) -> Result<Tag> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

/// Write the unnamed network-NBT root used by protocol 47 item stacks.
pub fn write_network<W: Write>(_writer: &mut W, _tag: &Tag) -> Result<()> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

pub fn from_bytes(_bytes: &[u8]) -> Result<Tag> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

pub fn to_bytes(_tag: &Tag) -> Result<Vec<u8>> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

pub fn read_gzip<R: Read>(_reader: &mut R) -> Result<(String, Tag)> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

pub fn write_gzip<W: Write>(_writer: &mut W, _name: &str, _tag: &Tag) -> Result<()> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

pub fn read_zlib<R: Read>(_reader: &mut R) -> Result<(String, Tag)> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

pub fn write_zlib<W: Write>(_writer: &mut W, _name: &str, _tag: &Tag) -> Result<()> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

/// Read a gzip-compressed NBT file (`level.dat`, `playerdata/*.dat`).
pub fn read_file(_path: &Path) -> Result<(String, Tag)> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

/// Write a gzip-compressed NBT file atomically.
pub fn write_file(_path: &Path, _name: &str, _tag: &Tag) -> Result<()> {
    Err(NbtError::Other("rc-nbt implementation pending".into()))
}

/// Anvil `.mca` region file with 32x32 chunks and 4 KiB sectors.
#[derive(Debug)]
pub struct RegionFile {
    _private: (),
}

impl RegionFile {
    /// Open or create a read/write region file.
    pub fn open(_path: impl AsRef<Path>) -> Result<Self> {
        Err(NbtError::Other("rc-nbt implementation pending".into()))
    }

    /// Open an existing region file without modifying it.
    pub fn open_readonly(_path: impl AsRef<Path>) -> Result<Self> {
        Err(NbtError::Other("rc-nbt implementation pending".into()))
    }

    /// True if the chunk exists in the location table.
    pub fn has_chunk(&self, _local_chunk_x: usize, _local_chunk_z: usize) -> bool {
        false
    }

    /// Read and decompress one chunk. Coordinates are 0..32 inside the region.
    pub fn read_chunk(&mut self, _local_chunk_x: usize, _local_chunk_z: usize) -> Result<Option<Tag>> {
        Err(NbtError::Other("rc-nbt implementation pending".into()))
    }

    /// Compress and write one chunk. Coordinates are 0..32 inside the region.
    pub fn write_chunk(&mut self, _local_chunk_x: usize, _local_chunk_z: usize, _tag: &Tag) -> Result<()> {
        Err(NbtError::Other("rc-nbt implementation pending".into()))
    }

    /// Remove a chunk from the location table and free its sectors.
    pub fn remove_chunk(&mut self, _local_chunk_x: usize, _local_chunk_z: usize) -> Result<()> {
        Err(NbtError::Other("rc-nbt implementation pending".into()))
    }

    /// List existing local chunk coordinates.
    pub fn chunks(&self) -> Vec<(usize, usize)> {
        Vec::new()
    }

    pub fn flush(&mut self) -> Result<()> {
        Err(NbtError::Other("rc-nbt implementation pending".into()))
    }
}
