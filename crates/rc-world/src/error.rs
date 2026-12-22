use thiserror::Error;

pub type Result<T> = std::result::Result<T, WorldError>;

#[derive(Debug, Error)]
pub enum WorldError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("NBT error: {0}")]
    Nbt(#[from] rc_nbt::NbtError),
    #[error("invalid chunk data: {0}")]
    InvalidChunk(String),
    #[error("invalid world data: {0}")]
    InvalidWorld(String),
    #[error("world directory is read-only: {0}")]
    ReadOnly(String),
}
