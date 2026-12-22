//! Named Binary Tag (NBT) and Anvil region file support for Minecraft 1.8.9.
//!
//! The crate is split into:
//!
//! - [`Tag`] and [`Compound`]: the thirteen NBT tag types.
//! - [`read_named`] / [`write_named`]: standard named-root NBT.
//! - [`read_network`] / [`write_network`]: unnamed-root network NBT used in
//!   protocol 47 item stacks.
//! - gzip and zlib stream helpers, plus atomic gzip files for `level.dat` and
//!   player data.
//! - [`RegionFile`]: Anvil `.mca` region files with zlib/gzip/uncompressed
//!   inline chunks and external `.mcc` chunk support.
//!
//! All multi-byte numbers are big-endian, strings are Java Modified UTF-8, and
//! malformed input is rejected at the boundary.
//!
//! # Safety limits
//!
//! Inputs are bounded to prevent stack exhaustion, huge allocations, and
//! decompression bombs: nesting depth 64, lists up to 4,194,304 elements,
//! compounds up to 2,097,152 entries, byte arrays up to 64 MiB, int arrays up
//! to 16M entries, long arrays up to 8M entries, and decompressed streams up
//! to 128 MiB. These are well above 1.8.9 chunk, level and player files.
//!
//! # Verification
//!
//! `tests/vanilla_compat.rs` is an optional ignored test that reads a world
//! saved by the real 1.8.9 server, validates `level.dat` and every region
//! chunk, and round-trips all chunks and `level.dat` through this crate. Run
//! it with `RC_VANILLA_WORLD=/path/to/world cargo test -p rc-nbt --test
//! vanilla_compat -- --ignored --nocapture`.

mod codec;
mod error;
mod file;
mod region;
mod tag;

pub use codec::{
    from_bytes, read_gzip, read_named, read_network, read_zlib, to_bytes, write_gzip, write_named,
    write_network, write_zlib,
};
pub use error::{NbtError, Result};
pub use file::{read_file, write_file};
pub use region::{RegionFile, COMPRESSION_GZIP, COMPRESSION_NONE, COMPRESSION_ZLIB, SECTOR_BYTES};
pub use tag::{
    Compound, Tag, TAG_BYTE, TAG_BYTE_ARRAY, TAG_COMPOUND, TAG_DOUBLE, TAG_END, TAG_FLOAT, TAG_INT,
    TAG_INT_ARRAY, TAG_LIST, TAG_LONG, TAG_LONG_ARRAY, TAG_SHORT, TAG_STRING,
};
