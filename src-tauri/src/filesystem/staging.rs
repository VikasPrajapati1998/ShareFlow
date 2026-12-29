//! Received content is first written to a staging folder and moved into place at the end.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::error::{Error, ErrorCode, Result};
use crate::filesystem::safe_path::numbered;

const PREFIX: &str = ".shareflow-";
const RECORD_EXTENSION: &str = "staging";

/// A temporary folder that is deleted when dropped. A small record of its location lets
/// the next start delete it if the program was ended by force.
pub struct StagingFolder {
    path: PathBuf,
    record: PathBuf,
}

impl StagingFolder {
    /// Creates a new folder inside `parent`, so that files can later be moved without
    /// copying. The record is written to `records`.
    pub fn create(parent: &Path, records: &Path) -> Result<Self> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let path = parent.join(format!("{PREFIX}{id}"));
        let record = records.join(format!("{id}.{RECORD_EXTENSION}"));
        fs::write(&record, path.as_os_str().as_encoded_bytes()).map_err(|e| Error::file("ShareFlow data", e))?;
        // From here on dropping cleans up, also after an error.
        let folder = Self { path, record };
        fs::create_dir(&folder.path).map_err(|e| Error::file(&parent.display().to_string(), e))?;
        Ok(folder)
    }

    /// The path of the staged content of one manifest entry.
    pub fn file(&self, id: u32) -> PathBuf {
        self.path.join(format!("{id}.part"))
    }

    fn backup(&self, id: u32) -> PathBuf {
        self.path.join(format!("{id}.old"))
    }
}

impl Drop for StagingFolder {
    fn drop(&mut self) {
        remove_recorded(&self.path, &self.record);
    }
}

fn remove_recorded(folder: &Path, record: &Path) {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            // The record stays, so that the next start tries again.
            tracing::warn!(%error, "a staging folder could not be removed");
        }
        _ => {
            if let Err(error) = fs::remove_file(record) {
                tracing::warn!(%error, "a staging record could not be removed");
            }
        }
    }
}

/// Deletes staging folders left by a program that was ended by force. Call it only while
/// no other copy of the program uses `records`.
pub fn remove_leftovers(records: &Path) {
    let Ok(entries) = fs::read_dir(records) else { return };
    for record in entries.flatten().map(|e| e.path()) {
        if record.extension().is_none_or(|e| e != RECORD_EXTENSION) {
            continue;
        }
        let Ok(Ok(folder)) = fs::read(&record).map(String::from_utf8) else { continue };
        let folder = PathBuf::from(folder);
        // Only a folder with the name this program gives, and the ID of this very record.
        let expected = format!("{PREFIX}{}", record.file_stem().unwrap_or_default().to_string_lossy());
        if folder.is_absolute() && folder.file_name().is_some_and(|n| n == expected.as_str()) {
            remove_recorded(&folder, &record);
        }
    }
}

/// Checks that the drive of `folder` can hold a file of `size` bytes. FAT32, which many USB
/// drives use, ends just below 4 GB, and that should not surface after 4 GB of transfer.
pub fn check_file_size(folder: &Path, name: &str, size: u64) -> Result<()> {
    if size <= u64::from(u32::MAX) {
        return Ok(());
    }
    let probe = folder.join(format!("{PREFIX}{}", uuid::Uuid::new_v4().simple()));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|e| Error::file(&folder.display().to_string(), e))?;
    // Reserves the size without writing content.
    let result = file.set_len(size);
    drop(file);
    if let Err(error) = fs::remove_file(&probe) {
        tracing::warn!(%error, "the size probe could not be removed");
    }
    result.map_err(|e| {
        Error::new(
            ErrorCode::InvalidInput,
            format!("The drive of this folder cannot store \"{name}\", because it is larger than 4 GB. Choose a folder on another drive."),
        )
        .caused_by(e)
    })
}

/// Checks that `relative` can be used as a folder below `destination`: existing parts must
/// be real folders, not files or links, which could lead out of the destination.
pub fn check_folder(destination: &Path, relative: &Path) -> Result<()> {
    let mut path = destination.to_owned();
    for part in relative.iter() {
        path.push(part);
        if !is_real_folder(&path)? {
            return Ok(());
        }
    }
    Ok(())
}

/// Tells whether a folder exists; a file or link in its place is an error.
fn is_real_folder(path: &Path) -> Result<bool> {
    let shown = path.file_name().unwrap_or_default().to_string_lossy();
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_symlink() => Err(Error::new(
            ErrorCode::PermissionDenied,
            format!("\"{shown}\" in the destination is a link to another place. Choose a different folder."),
        )),
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(Error::new(
            ErrorCode::DestinationExists,
            format!("A folder \"{shown}\" is needed, but a file with that name exists. Choose a different folder."),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::file(&shown, e)),
    }
}

/// Moves verified files into the destination. Unless `commit` is called, dropping it
/// restores what was there before.
pub struct Placement<'a> {
    staging: &'a StagingFolder,
    destination: &'a Path,
    folders: Vec<PathBuf>,
    files: Vec<PathBuf>,
    /// Backup and original location of replaced files.
    replaced: Vec<(PathBuf, PathBuf)>,
    committed: bool,
}

impl<'a> Placement<'a> {
    /// Starts with nothing placed.
    pub fn new(staging: &'a StagingFolder, destination: &'a Path) -> Self {
        Self { staging, destination, folders: vec![], files: vec![], replaced: vec![], committed: false }
    }

    /// Creates a folder and its parents.
    pub fn folder(&mut self, relative: &Path) -> Result<PathBuf> {
        let mut path = self.destination.to_owned();
        for part in relative.iter() {
            path.push(part);
            if !is_real_folder(&path)? {
                fs::create_dir(&path).map_err(|e| Error::file(&part.to_string_lossy(), e))?;
                self.folders.push(path.clone());
            }
        }
        Ok(path)
    }

    /// Moves the staged file `id` to its place. With `replace`, an existing file is set
    /// aside first; otherwise the new file gets a free name.
    pub fn file(&mut self, id: u32, relative: &Path, replace: bool) -> Result<()> {
        let parent = self.folder(relative.parent().unwrap_or(Path::new("")))?;
        let target = parent.join(relative.file_name().unwrap_or_default());
        if replace && fs::symlink_metadata(&target).is_ok_and(|m| !m.is_dir()) {
            let backup = self.staging.backup(id);
            fs::rename(&target, &backup)
                .map_err(|e| Error::file(&target.file_name().unwrap_or_default().to_string_lossy(), e))?;
            self.replaced.push((backup, target.clone()));
        }
        self.files.push(place(&self.staging.file(id), &target)?);
        Ok(())
    }

    /// Keeps everything.
    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for Placement<'_> {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        for file in &self.files {
            if let Err(error) = fs::remove_file(file) {
                tracing::warn!(%error, "a placed file could not be removed again");
            }
        }
        for (backup, original) in &self.replaced {
            if let Err(error) = fs::rename(backup, original) {
                tracing::error!(%error, "a replaced file could not be restored");
            }
        }
        for folder in self.folders.iter().rev() {
            // Fails if somebody else put something in it, and then it should stay.
            let _ = fs::remove_dir(folder);
        }
    }
}

/// Moves a staged file to `target`, or to a numbered name if that exists, and returns the
/// path. An existing file is never touched, even if it appeared a moment ago: the name is
/// first claimed by creating it exclusively.
fn place(staged: &Path, target: &Path) -> Result<PathBuf> {
    let shown = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for number in 0.. {
        let candidate = if number == 0 { target.to_owned() } else { numbered(target, number) };
        if fs::symlink_metadata(&candidate).is_ok() {
            continue;
        }
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(claimed) => {
                drop(claimed);
                return match fs::rename(staged, &candidate) {
                    Ok(()) => Ok(candidate),
                    Err(e) => {
                        // Removes only the empty file created just above.
                        let _ = fs::remove_file(&candidate);
                        Err(Error::file(&shown, e))
                    }
                };
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(Error::file(&shown, e)),
        }
    }
    Err(ErrorCode::DestinationExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        target: tempfile::TempDir,
        _records: tempfile::TempDir,
        staging: StagingFolder,
    }

    fn fixture(staged: &[&str]) -> Fixture {
        let (target, records) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let staging = StagingFolder::create(target.path(), records.path()).unwrap();
        for (id, content) in (0..).zip(staged) {
            fs::write(staging.file(id), content).unwrap();
        }
        Fixture { target, _records: records, staging }
    }

    #[test]
    fn placing_never_overwrites_unless_asked() {
        let f = fixture(&["new", "newer"]);
        let target = f.target.path();
        fs::write(target.join("a.txt"), "old").unwrap();
        let mut placement = Placement::new(&f.staging, target);
        placement.file(0, Path::new("a.txt"), false).unwrap();
        assert_eq!(fs::read_to_string(target.join("a.txt")).unwrap(), "old");
        assert_eq!(fs::read_to_string(target.join("a (1).txt")).unwrap(), "new");
        placement.file(1, Path::new("a.txt"), true).unwrap();
        placement.commit();
        assert_eq!(fs::read_to_string(target.join("a.txt")).unwrap(), "newer");
    }

    #[test]
    fn a_folder_in_the_way_is_kept() {
        let f = fixture(&["x"]);
        fs::create_dir(f.target.path().join("a")).unwrap();
        let mut placement = Placement::new(&f.staging, f.target.path());
        placement.file(0, Path::new("a"), true).unwrap();
        placement.commit();
        assert!(f.target.path().join("a").is_dir() && f.target.path().join("a (1)").is_file());
    }

    #[test]
    fn a_failure_restores_the_destination() {
        let f = fixture(&["new", "new"]);
        let target = f.target.path();
        fs::write(target.join("a.txt"), "old").unwrap();
        let mut placement = Placement::new(&f.staging, target);
        placement.file(0, Path::new("a.txt"), true).unwrap();
        placement.file(1, Path::new("folder/b.txt"), false).unwrap();
        assert!(placement.file(2, Path::new("missing.txt"), false).is_err());
        drop(placement);
        assert_eq!(fs::read_to_string(target.join("a.txt")).unwrap(), "old");
        assert!(!target.join("folder").exists() && !target.join("missing.txt").exists());
    }

    #[test]
    fn staging_folders_are_removed_also_after_a_crash() {
        let (parent, records) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let count = |dir: &tempfile::TempDir| fs::read_dir(dir.path()).unwrap().count();
        let staging = StagingFolder::create(parent.path(), records.path()).unwrap();
        fs::write(staging.file(0), "x").unwrap();
        drop(staging);
        assert_eq!((count(&parent), count(&records)), (0, 0));

        std::mem::forget(StagingFolder::create(parent.path(), records.path()).unwrap());
        assert_eq!((count(&parent), count(&records)), (1, 1));
        // A manipulated record must not lead to the deletion of anything else.
        let precious = parent.path().join("precious");
        fs::create_dir(&precious).unwrap();
        fs::write(records.path().join("abc.staging"), precious.to_str().unwrap()).unwrap();
        remove_leftovers(records.path());
        assert_eq!((count(&parent), count(&records)), (1, 1));
        assert!(precious.is_dir());
    }

    #[test]
    fn links_in_the_destination_are_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let link = dir.path().join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        #[cfg(windows)]
        {
            // Junctions need no special rights, unlike symbolic links.
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .args([&link, outside.path()])
                .output()
                .unwrap()
                .status;
            assert!(status.success());
        }
        assert_eq!(check_folder(dir.path(), Path::new("link/sub")).unwrap_err().code, ErrorCode::PermissionDenied);
        let records = tempfile::tempdir().unwrap();
        let staging = StagingFolder::create(dir.path(), records.path()).unwrap();
        let mut placement = Placement::new(&staging, dir.path());
        assert_eq!(placement.folder(Path::new("link/sub")).unwrap_err().code, ErrorCode::PermissionDenied);
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        assert!(placement.folder(Path::new("real/sub")).unwrap().is_dir());
    }
}
