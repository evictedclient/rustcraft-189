//! Error type shared by the NBT and Anvil layers.

/// Convenience result alias for this crate.
pub type Result<T> = std::result::Result<T, NbtError>;

/// Errors produced while reading, writing, or validating NBT data.
#[derive(Debug, thiserror::Error)]
pub enum NbtError {
    /// An underlying file or stream operation failed.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// The data is malformed or exceeds a safety limit.
    #[error("invalid NBT: {0}")]
    Invalid(String),
    /// A region file operation is invalid for the requested state.
    #[error("NBT error: {0}")]
    Other(String),
}
