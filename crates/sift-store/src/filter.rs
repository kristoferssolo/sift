//! Loot filter files: atomic saves, conflict detection and checkpoints

use crate::{Error, stage, sync_dir};
use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

/// Checkpoints kept per filter file; the oldest go first
pub const CHECKPOINT_LIMIT: usize = 20;

/// How a filter file changed on disk after it was loaded
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterChange {
    Modified,
    /// Deleted or renamed
    Missing,
}

/// A copy of a filter file from before a save
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    path: PathBuf,
    millis: u64,
}

impl Checkpoint {
    #[must_use]
    pub fn taken(&self) -> SystemTime {
        UNIX_EPOCH
            .checked_add(Duration::from_millis(self.millis))
            .unwrap_or(UNIX_EPOCH)
    }

    /// Bytes the filter file had
    ///
    /// # Errors
    /// Returns an error when the copy cannot be read
    pub fn read(&self) -> Result<Vec<u8>, Error> {
        Ok(fs::read(&self.path)?)
    }

    fn parse(path: PathBuf) -> Option<Self> {
        let digits = path.file_name()?.to_str()?.strip_suffix(EXTENSION)?;
        let millis = digits.parse().ok()?;
        Some(Self { path, millis })
    }
}

const EXTENSION: &str = ".filter";
/// Has no [`EXTENSION`], so it is never taken for a checkpoint
const NOTE: &str = "note";

/// A filter file and the bytes it held when it was last loaded or saved
///
/// Bytes pass through unread, so encoding and line endings are the caller's.
/// All calls block on the disk.
#[derive(Debug)]
pub struct FilterFile {
    /// Resolved, so saving through a symbolic link keeps the link
    path: PathBuf,
    bytes: Vec<u8>,
    checkpoints: PathBuf,
}

impl FilterFile {
    /// Read a filter; its checkpoints live under `data`, the application's
    /// data directory, where the game does not list them as filters
    ///
    /// # Errors
    /// Returns an error when the file cannot be read
    pub fn load(path: &Path, data: &Path) -> Result<Self, Error> {
        let path = fs::canonicalize(path)?;
        let bytes = fs::read(&path)?;
        let checkpoints = data
            .join("filter-checkpoints")
            .join(format!("{:016x}", path_key(&path)));
        Ok(Self {
            path,
            bytes,
            checkpoints,
        })
    }

    /// The file itself, with symbolic links resolved
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Bytes last loaded or saved
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Replace the file, keeping its current bytes as a checkpoint
    ///
    /// The new bytes are written next to the file and renamed over it, so an
    /// interrupted save leaves either the old file or the new one. An error
    /// means the file was not replaced. Saving the bytes the file already has
    /// does nothing.
    ///
    /// After a [`Error::FilterConflict`], load the file again and decide what
    /// to keep; saving from the new [`FilterFile`] checkpoints the other
    /// version first. The comparison with the disk is the last step before
    /// the rename. A write by another program between the two is lost, since
    /// no portable call does both at once.
    ///
    /// # Errors
    /// Returns [`Error::FilterConflict`] when the file no longer holds the
    /// bytes last loaded or saved, [`Error::FilterReadOnly`] when it is write
    /// protected, and filesystem failures
    pub fn save(&mut self, bytes: Vec<u8>) -> Result<(), Error> {
        self.check_unchanged()?;
        if bytes == self.bytes {
            return Ok(());
        }
        let permissions = fs::metadata(&self.path)?.permissions();
        if permissions.readonly() {
            return Err(Error::FilterReadOnly);
        }
        let next = self.stage(&bytes)?;
        if cfg!(unix) {
            // Temporary files are private; on Windows the folder's rules apply
            next.as_file().set_permissions(permissions)?;
        }
        self.checkpoint()?;
        self.check_unchanged()?;
        next.persist(&self.path).map_err(|e| e.error)?;
        self.bytes = bytes;
        // The rename is atomic either way; a file system that cannot flush a
        // directory only delays when it becomes durable
        let _ = self.path.parent().map(sync_dir);
        Ok(())
    }

    /// Checkpoints of this file, newest first
    ///
    /// # Errors
    /// Returns an error when the checkpoint directory cannot be read
    pub fn checkpoints(&self) -> Result<Vec<Checkpoint>, Error> {
        let entries = match fs::read_dir(&self.checkpoints) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let mut checkpoints = entries
            .map(|entry| Ok(Checkpoint::parse(entry?.path())))
            .filter_map(Result::transpose)
            .collect::<io::Result<Vec<_>>>()?;
        checkpoints.sort_by_key(|checkpoint| std::cmp::Reverse(checkpoint.millis));
        Ok(checkpoints)
    }

    /// Save a checkpoint's bytes over the file, which takes a checkpoint of
    /// the file first
    ///
    /// # Errors
    /// Fails like [`FilterFile::save`], and when the checkpoint is unreadable
    pub fn restore(&mut self, checkpoint: &Checkpoint) -> Result<(), Error> {
        self.save(checkpoint.read()?)
    }

    /// The note last kept with [`FilterFile::set_note`]
    #[must_use]
    pub fn note(&self) -> Option<String> {
        fs::read_to_string(self.checkpoints.join(NOTE)).ok()
    }

    /// Keep a short note about this file beside its checkpoints, for what
    /// Sift found out about the filter and its text no longer tells
    ///
    /// # Errors
    /// Returns filesystem failures, after which the old note may be gone
    pub fn set_note(&self, note: &str) -> Result<(), Error> {
        fs::create_dir_all(&self.checkpoints)?;
        Ok(fs::write(self.checkpoints.join(NOTE), note)?)
    }

    fn stage(&self, bytes: &[u8]) -> Result<NamedTempFile, Error> {
        let dir = self.path.parent().ok_or(ErrorKind::InvalidInput);
        stage(dir.map_err(io::Error::from)?, bytes)
    }

    fn check_unchanged(&self) -> Result<(), Error> {
        match fs::read(&self.path) {
            Ok(bytes) if bytes == self.bytes => Ok(()),
            Ok(_) => Err(Error::FilterConflict(FilterChange::Modified)),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                Err(Error::FilterConflict(FilterChange::Missing))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Keep the loaded bytes, unless the newest checkpoint already has them
    fn checkpoint(&self) -> Result<(), Error> {
        fs::create_dir_all(&self.checkpoints)?;
        let kept = self.checkpoints()?;
        let newest = kept.first().and_then(|newest| newest.read().ok());
        if newest.as_ref() == Some(&self.bytes) {
            return Ok(());
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
            .unwrap_or_default();
        // Keep the order when the clock stands still or goes back
        let after_newest = kept.first().map_or(0, |c| c.millis.saturating_add(1));
        let millis = now.max(after_newest);
        stage(&self.checkpoints, &self.bytes)?
            .persist_noclobber(self.checkpoints.join(format!("{millis}{EXTENSION}")))
            .map_err(|e| e.error)?;
        sync_dir(&self.checkpoints)?;
        for old in kept.iter().skip(CHECKPOINT_LIMIT.saturating_sub(1)) {
            // One that cannot go now, such as an open file on Windows, must
            // not block the save; the next checkpoint tries again
            let _ = fs::remove_file(&old.path);
        }
        Ok(())
    }
}

/// FNV-1a: names a checkpoint directory the same way in every Sift release,
/// which the standard library's hasher does not promise
fn path_key(path: &Path) -> u64 {
    let bytes = path.as_os_str().as_encoded_bytes();
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::{TempDir, tempdir};

    fn filter(bytes: &[u8]) -> (TempDir, FilterFile) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("my.filter");
        fs::write(&path, bytes).unwrap();
        let file = FilterFile::load(&path, &dir.path().join("data")).unwrap();
        (dir, file)
    }

    /// Everything a save does before the rename, then a crash
    #[test]
    fn a_crash_before_the_rename_leaves_the_old_file() {
        let (dir, mut file) = filter(b"old");
        let staged = file.stage(b"ne").unwrap();
        file.checkpoint().unwrap();
        // A killed process never runs the destructor that deletes the file
        let (_, leftover) = staged.keep().unwrap();
        assert_eq!(fs::read(file.path()).unwrap(), b"old");
        assert_ne!(leftover.extension(), Some("filter".as_ref()));

        let path = file.path().to_owned();
        file = FilterFile::load(&path, &dir.path().join("data")).unwrap();
        file.save(b"new".to_vec()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        // The crashed save had already taken this checkpoint
        assert_eq!(file.checkpoints().unwrap().len(), 1);
    }

    #[test]
    fn a_failed_checkpoint_stops_the_save() {
        let (_dir, mut file) = filter(b"old");
        fs::create_dir_all(file.checkpoints.parent().unwrap()).unwrap();
        fs::write(&file.checkpoints, b"in the way").unwrap();
        assert!(matches!(file.save(b"new".to_vec()), Err(Error::Io(_))));
        assert_eq!(fs::read(file.path()).unwrap(), b"old");
        assert_eq!(file.bytes(), b"old");
        let folder = fs::read_dir(file.path().parent().unwrap()).unwrap();
        assert_eq!(folder.count(), 2, "the staged file is gone");
    }

    #[test]
    fn checkpoints_stay_in_order_when_the_clock_goes_back() {
        let (_dir, mut file) = filter(b"0");
        fs::create_dir_all(&file.checkpoints).unwrap();
        let future = u64::from(u32::MAX).saturating_mul(1000);
        let from_future = format!("{future}{EXTENSION}");
        fs::write(file.checkpoints.join(from_future), b"future").unwrap();
        file.save(b"1".to_vec()).unwrap();
        let checkpoints = file.checkpoints().unwrap();
        let bytes: Vec<_> = checkpoints.iter().map(|c| c.read().unwrap()).collect();
        assert_eq!(bytes, [b"0".to_vec(), b"future".to_vec()]);
    }

    #[test]
    fn path_keys_are_stable() {
        // Published FNV-1a test vectors
        assert_eq!(path_key(Path::new("")), 0xcbf2_9ce4_8422_2325);
        assert_eq!(path_key(Path::new("foobar")), 0x8594_4171_f739_67e8);
    }
}
