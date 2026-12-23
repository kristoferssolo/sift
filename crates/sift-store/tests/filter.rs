//! Filter files in a temporary directory
#![cfg(test)]

use sift_store::{CHECKPOINT_LIMIT, Checkpoint, Error, FilterChange, FilterFile};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};

/// CRLF, a byte order mark and bytes that are not UTF-8
const ORIGINAL: &[u8] = b"\xEF\xBB\xBFShow\r\n\tClass \"\xFF\"\r\n";

struct Folder {
    dir: TempDir,
    path: PathBuf,
}

impl Folder {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        let path = dir.path().join("my.filter");
        fs::write(&path, ORIGINAL).unwrap();
        Self { dir, path }
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    fn load(&self) -> FilterFile {
        FilterFile::load(&self.path, &self.data()).unwrap()
    }
}

fn contents(checkpoints: &[Checkpoint]) -> Vec<Vec<u8>> {
    checkpoints.iter().map(|c| c.read().unwrap()).collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn saving_replaces_the_file_and_keeps_a_checkpoint() {
    let folder = Folder::new();
    let mut file = folder.load();
    assert_eq!(file.bytes(), ORIGINAL);
    assert_eq!(file.checkpoints().unwrap(), []);

    file.save(b"Hide\n".to_vec()).unwrap();
    assert_eq!(fs::read(&folder.path).unwrap(), b"Hide\n");
    let checkpoints = file.checkpoints().unwrap();
    assert_eq!(contents(&checkpoints), [ORIGINAL]);
    let age = checkpoints[0].taken().elapsed();
    assert!(age.is_ok_and(|age| age.as_secs() < 60));

    // The same bytes again are not a save
    file.save(b"Hide\n".to_vec()).unwrap();
    assert_eq!(file.checkpoints().unwrap().len(), 1);
    // The game lists only the filter, and no temporary file stays behind
    assert_eq!(names(folder.dir.path()), ["data", "my.filter"]);
}

#[test]
fn restoring_brings_the_bytes_back_and_can_be_reversed() {
    let folder = Folder::new();
    let mut file = folder.load();
    file.save(b"second".to_vec()).unwrap();
    let first = file.checkpoints().unwrap().remove(0);
    file.restore(&first).unwrap();
    assert_eq!(fs::read(&folder.path).unwrap(), ORIGINAL);
    assert_eq!(file.bytes(), ORIGINAL);

    // Another session finds the same checkpoints
    let mut file = folder.load();
    let checkpoints = file.checkpoints().unwrap();
    assert_eq!(contents(&checkpoints), [b"second", ORIGINAL]);
    file.restore(&checkpoints[0]).unwrap();
    assert_eq!(fs::read(&folder.path).unwrap(), b"second");
}

#[test]
fn only_the_newest_checkpoints_stay() {
    let folder = Folder::new();
    let mut file = folder.load();
    let saves = CHECKPOINT_LIMIT.saturating_add(5);
    for save in 0..saves {
        file.save(save.to_string().into_bytes()).unwrap();
    }
    let checkpoints = file.checkpoints().unwrap();
    let expected: Vec<_> = (0..saves.saturating_sub(1))
        .rev()
        .take(CHECKPOINT_LIMIT)
        .map(|save| save.to_string().into_bytes())
        .collect();
    assert_eq!(contents(&checkpoints), expected);

    // Restoring the oldest one works although the save then drops it
    file.restore(checkpoints.last().unwrap()).unwrap();
    assert_eq!(Some(file.bytes()), expected.last().map(Vec::as_slice));
    assert_eq!(file.checkpoints().unwrap().len(), CHECKPOINT_LIMIT);
}

#[test]
fn a_file_changed_elsewhere_is_never_overwritten() {
    let folder = Folder::new();
    let mut file = folder.load();
    // The same length, so only the bytes tell
    let theirs = ORIGINAL.to_ascii_uppercase();
    fs::write(&folder.path, &theirs).unwrap();
    for bytes in [b"mine".to_vec(), ORIGINAL.to_vec()] {
        assert!(matches!(
            file.save(bytes),
            Err(Error::FilterConflict(FilterChange::Modified))
        ));
    }
    assert_eq!(fs::read(&folder.path).unwrap(), theirs);
    assert_eq!(file.checkpoints().unwrap(), []);

    // Loading again accepts their version, which the next save keeps
    let mut file = folder.load();
    file.save(b"mine".to_vec()).unwrap();
    assert_eq!(contents(&file.checkpoints().unwrap()), [theirs]);
}

#[test]
fn a_deleted_file_is_not_brought_back() {
    let folder = Folder::new();
    let mut file = folder.load();
    fs::remove_file(&folder.path).unwrap();
    assert!(matches!(
        file.save(b"mine".to_vec()),
        Err(Error::FilterConflict(FilterChange::Missing))
    ));
    assert!(!folder.path.exists());
    assert!(matches!(
        FilterFile::load(&folder.path, &folder.data()),
        Err(Error::Io(_))
    ));
}

#[test]
fn write_protected_files_stay() {
    let folder = Folder::new();
    let mut file = folder.load();
    let writable = fs::metadata(&folder.path).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&folder.path, read_only).unwrap();
    assert!(matches!(
        file.save(b"mine".to_vec()),
        Err(Error::FilterReadOnly)
    ));
    assert_eq!(fs::read(&folder.path).unwrap(), ORIGINAL);
    // Windows cannot delete the folder otherwise
    fs::set_permissions(&folder.path, writable).unwrap();
}

#[test]
fn filters_with_one_name_have_their_own_checkpoints() {
    let (a, b) = (Folder::new(), Folder::new());
    let mut first = FilterFile::load(&a.path, &a.data()).unwrap();
    let second = FilterFile::load(&b.path, &a.data()).unwrap();
    first.save(b"changed".to_vec()).unwrap();
    assert_eq!(first.checkpoints().unwrap().len(), 1);
    assert_eq!(second.checkpoints().unwrap(), []);
}

#[cfg(unix)]
#[test]
fn links_and_permissions_survive_a_save() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let folder = Folder::new();
    let link = folder.dir.path().join("link.filter");
    symlink(&folder.path, &link).unwrap();
    fs::set_permissions(&folder.path, fs::Permissions::from_mode(0o640)).unwrap();
    let mut file = FilterFile::load(&link, &folder.data()).unwrap();
    file.save(b"new".to_vec()).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read(&folder.path).unwrap(), b"new");
    let mode = fs::metadata(&folder.path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
}

#[test]
fn a_note_stays_with_its_file_and_is_no_checkpoint() {
    let folder = Folder::new();
    let file = folder.load();
    assert_eq!(file.note(), None);
    file.set_note("ruthless").unwrap();
    file.set_note("normal").unwrap();
    assert_eq!(folder.load().note().as_deref(), Some("normal"));
    assert_eq!(file.checkpoints().unwrap(), []);
    let other = folder.dir.path().join("other.filter");
    fs::write(&other, ORIGINAL).unwrap();
    let other = FilterFile::load(&other, &folder.data()).unwrap();
    assert_eq!(other.note(), None);
}
