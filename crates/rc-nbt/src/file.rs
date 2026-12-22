//! Whole-file NBT helpers (`level.dat`, `playerdata/<uuid>.dat`).

use crate::codec::{read_gzip, write_named};
use crate::error::{NbtError, Result};
use crate::tag::Tag;
use flate2::Compression;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Removes a temporary file on drop unless disarmed.
struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn temp_path_for(target: &Path) -> Result<PathBuf> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = target
        .file_name()
        .ok_or_else(|| NbtError::Other(format!("path has no file name: {}", target.display())))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_name = format!(
        ".{}.{}.{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        seq,
        nanos
    );
    Ok(parent.join(temp_name))
}

/// Read a gzip-compressed NBT file (`level.dat`, `playerdata/*.dat`).
pub fn read_file(path: &Path) -> Result<(String, Tag)> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    read_gzip(&mut reader)
}

/// Write a gzip-compressed NBT file atomically.
///
/// The data is written and synced to a uniquely named temporary file in the
/// same directory, then renamed over the destination. Parent directories are
/// created if needed. On failure, the temporary file is removed and any
/// existing destination is left untouched.
pub fn write_file(path: &Path, name: &str, tag: &Tag) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let temp_path = temp_path_for(path)?;
    let mut guard = TempFileGuard::new(temp_path.clone());

    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)?;
    {
        let mut buffered = BufWriter::new(file);
        {
            let mut encoder = flate2::write::GzEncoder::new(&mut buffered, Compression::default());
            write_named(&mut encoder, name, tag)?;
            encoder.finish()?;
        }
        buffered.flush()?;
        buffered.get_ref().sync_all()?;
    }

    fs::rename(&temp_path, path)?;
    guard.disarm();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tag::Compound;

    fn sample() -> Tag {
        let mut root = Compound::new();
        root.insert("LevelName".into(), Tag::String("Atomic Test".into()));
        root.insert("RandomSeed".into(), Tag::Long(0x0123_4567_89ab_cdef));
        Tag::Compound(root)
    }

    #[test]
    fn writes_reads_and_overwrites_atomically_creating_parents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/deeper/level.dat");
        write_file(&path, "", &sample()).unwrap();
        let (name, tag) = read_file(&path).unwrap();
        assert_eq!(name, "");
        assert_eq!(tag, sample());

        // Overwrite with different content and verify no temporary files remain.
        let mut root = Compound::new();
        root.insert("version".into(), Tag::Int(19133));
        let replacement = Tag::Compound(root);
        write_file(&path, "root", &replacement).unwrap();
        let (name, tag) = read_file(&path).unwrap();
        assert_eq!(name, "root");
        assert_eq!(tag, replacement);

        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|n| n.to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp files left behind: {leftovers:?}"
        );
    }

    #[test]
    fn reading_non_nbt_file_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not.dat");
        fs::write(&path, b"definitely not gzip").unwrap();
        assert!(read_file(&path).is_err());
        assert!(read_file(&dir.path().join("missing.dat")).is_err());
    }
}
