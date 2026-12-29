//! What the sender selected: inspecting it for display and listing every file to send.

use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;
use walkdir::WalkDir;

use crate::error::{Error, ErrorCode, Result};
use crate::filesystem::safe_path::{display_path, UniquePaths};
use crate::model::{EntryKind, GB, MB};

/// Most files in one transfer; keeps the manifest small enough for one frame.
pub const MAX_FILES: usize = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    File,
    Folder,
}

/// A selected file or folder as shown in the list.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedItem {
    pub path: PathBuf,
    pub name: String,
    pub kind: ItemKind,
    pub mime: Option<String>,
    pub size: u64,
    pub file_count: usize,
}

/// A path that cannot be sent.
#[derive(Clone, Debug, Serialize)]
pub struct SkippedPath {
    pub path: PathBuf,
    pub reason: String,
}

/// The answer to `inspect_paths`.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Inspection {
    pub items: Vec<SelectedItem>,
    pub skipped: Vec<SkippedPath>,
}

/// One file that will be sent.
#[derive(Clone, Debug)]
pub struct Source {
    pub path: PathBuf,
    /// Where it goes on the receiving side, relative, with `/` separators.
    pub relative_path: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub kind: EntryKind,
}

/// Everything in a transfer.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub sources: Vec<Source>,
    /// Folders, listed so that empty ones are kept.
    pub folders: Vec<String>,
    /// Links and special files, which are not sent.
    pub omitted: Vec<PathBuf>,
}

impl Selection {
    /// Sum of all sizes.
    pub fn total_bytes(&self) -> u64 {
        self.sources.iter().map(|s| s.size).sum()
    }

    /// Refuses an empty selection and one above `max_bytes`.
    pub fn check_size(&self, max_bytes: u64) -> Result<()> {
        if self.sources.is_empty() && self.folders.is_empty() {
            return Err(Error::new(ErrorCode::InvalidInput, "Choose something to send first."));
        }
        let total = self.total_bytes();
        if total > max_bytes {
            return Err(too_large(total, max_bytes));
        }
        Ok(())
    }
}

/// The error for a transfer above the limit.
pub fn too_large(total: u64, max_bytes: u64) -> Error {
    Error::new(
        ErrorCode::TransferTooLarge,
        // The total is rounded up, so that one just above the limit never reads as equal to it.
        format!("This transfer is {}. The limit is {}.", size_text(total, true), size_text(max_bytes, false)),
    )
}

/// Writes a size in MB or GB with one decimal, for messages.
pub fn size_text(bytes: u64, round_up: bool) -> String {
    let (unit, name) = if bytes >= GB { (GB, "GB") } else { (MB, "MB") };
    let scaled = bytes.saturating_mul(10);
    let tenths = if round_up { scaled.div_ceil(unit) } else { scaled / unit };
    match tenths % 10 {
        0 => format!("{} {name}", tenths / 10),
        decimal => format!("{}.{decimal} {name}", tenths / 10),
    }
}

/// The MIME type suggested by a file name.
pub fn mime_type(name: &str) -> Option<String> {
    mime_guess::from_path(name).first().map(|m| m.essence_str().to_owned())
}

/// Describes files and folders for the selection list. Blocking.
pub fn inspect(paths: &[PathBuf]) -> Inspection {
    let mut result = Inspection::default();
    for path in paths {
        match inspect_one(path) {
            Ok((item, omitted)) => {
                result.items.push(item);
                let reason = "Links and special files are not sent.";
                result.skipped.extend(omitted.into_iter().map(|path| SkippedPath { path, reason: reason.to_owned() }));
            }
            Err(error) => result.skipped.push(SkippedPath { path: path.clone(), reason: error.message }),
        }
    }
    result
}

fn inspect_one(path: &Path) -> Result<(SelectedItem, Vec<PathBuf>)> {
    let name = file_name(path)?;
    let mut selection = Selection::default();
    let is_folder = add_path(path, &name, &mut selection)?;
    let item = SelectedItem {
        path: path.to_owned(),
        kind: if is_folder { ItemKind::Folder } else { ItemKind::File },
        mime: if is_folder { None } else { mime_type(&name) },
        name,
        size: selection.total_bytes(),
        file_count: selection.sources.len(),
    };
    Ok((item, selection.omitted))
}

/// Lists every file under the selected paths. Blocking.
pub fn collect(paths: &[PathBuf]) -> Result<Selection> {
    let mut selection = Selection::default();
    let mut names = UniquePaths::default();
    for path in paths {
        let name = display_path(&names.claim(PathBuf::from(file_name(path)?)));
        add_path(path, &name, &mut selection)?;
    }
    Ok(selection)
}

/// Adds a file or a folder's content and tells whether it was a folder.
fn add_path(path: &Path, name: &str, selection: &mut Selection) -> Result<bool> {
    let metadata = fs::metadata(path).map_err(|e| Error::file(name, e))?;
    if metadata.is_file() {
        add_file(path, name.to_owned(), &metadata, selection)?;
        return Ok(false);
    }
    if !metadata.is_dir() {
        return Err(Error::new(ErrorCode::InvalidInput, format!("\"{name}\" is not a file or folder.")));
    }
    // Links are not followed: they could lead outside the folder or in circles.
    for item in WalkDir::new(path).sort_by_file_name() {
        let item = item.map_err(|e| {
            let shown = e.path().unwrap_or(path).display().to_string();
            match e.into_io_error() {
                Some(io) => Error::file(&shown, io),
                None => Error::new(ErrorCode::InvalidInput, format!("\"{shown}\" could not be read.")),
            }
        })?;
        let inner = item.path().strip_prefix(path).unwrap_or(item.path());
        let relative = match display_path(inner) {
            inner if inner.is_empty() => name.to_owned(),
            inner => format!("{name}/{inner}"),
        };
        if item.file_type().is_dir() {
            selection.folders.push(relative);
            check_count(selection)?;
        } else if item.file_type().is_file() {
            let metadata = fs::symlink_metadata(item.path()).map_err(|e| Error::file(&relative, e))?;
            add_file(item.path(), relative, &metadata, selection)?;
        } else {
            selection.omitted.push(item.into_path());
        }
    }
    Ok(true)
}

fn add_file(path: &Path, relative_path: String, metadata: &Metadata, selection: &mut Selection) -> Result<()> {
    selection.sources.push(Source {
        path: path.to_owned(),
        relative_path,
        size: metadata.len(),
        modified: metadata.modified().ok(),
        kind: EntryKind::File,
    });
    check_count(selection)
}

fn check_count(selection: &Selection) -> Result<()> {
    if selection.sources.len() > MAX_FILES || selection.folders.len() > MAX_FILES {
        return Err(Error::new(
            ErrorCode::InvalidInput,
            format!("A transfer can have at most {MAX_FILES} files. Pack them into a ZIP file first."),
        ));
    }
    Ok(())
}

fn file_name(path: &Path) -> Result<String> {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| {
        Error::new(ErrorCode::InvalidInput, "A whole drive cannot be sent. Choose folders or files on it.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Photos/deep/empty")).unwrap();
        fs::write(dir.path().join("Photos/a.jpg"), b"12345").unwrap();
        fs::write(dir.path().join("Photos/deep/b.zip"), b"123").unwrap();
        fs::write(dir.path().join("note.txt"), b"1").unwrap();
        dir
    }

    #[test]
    fn inspection_describes_files_and_folders() {
        let dir = sample();
        let paths = ["Photos", "note.txt", "missing"].map(|n| dir.path().join(n));
        let result = inspect(&paths);
        assert_eq!(result.items.len(), 2);
        assert_eq!((result.items[0].kind, result.items[0].size, result.items[0].file_count), (ItemKind::Folder, 8, 2));
        assert_eq!(result.items[1].mime.as_deref(), Some("text/plain"));
        assert_eq!(result.skipped[0].path, paths[2]);
    }

    #[test]
    fn folders_keep_their_structure_and_empty_folders() {
        let dir = sample();
        let selection = collect(&[dir.path().join("Photos")]).unwrap();
        let files: Vec<_> = selection.sources.iter().map(|s| s.relative_path.as_str()).collect();
        assert_eq!(files, ["Photos/a.jpg", "Photos/deep/b.zip"]);
        assert_eq!(selection.folders, ["Photos", "Photos/deep", "Photos/deep/empty"]);
    }

    #[test]
    fn equal_names_from_different_folders_both_go() {
        let (one, two) = (sample(), sample());
        let selection = collect(&[one.path().join("note.txt"), two.path().join("note.txt")]).unwrap();
        let files: Vec<_> = selection.sources.iter().map(|s| s.relative_path.as_str()).collect();
        assert_eq!(files, ["note.txt", "note (1).txt"]);
    }

    #[test]
    fn the_size_limit_is_exact() {
        let sized = |size| Selection {
            sources: vec![Source { path: PathBuf::new(), relative_path: "x".into(), size, modified: None, kind: EntryKind::File }],
            ..Selection::default()
        };
        let max = crate::model::HARD_MAX_BYTES;
        assert!(sized(max).check_size(max).is_ok());
        let error = sized(max + 1).check_size(max).unwrap_err();
        assert_eq!(error.code, ErrorCode::TransferTooLarge);
        assert_eq!(error.message, "This transfer is 20.1 GB. The limit is 20 GB.");
        assert!(Selection::default().check_size(max).is_err());
    }

    #[test]
    fn sizes_are_rounded_in_the_chosen_direction() {
        assert_eq!(size_text(1500 * MB, false), "1.4 GB");
        assert_eq!(size_text(1500 * MB, true), "1.5 GB");
        assert_eq!((size_text(10 * MB, true), size_text(GB - 1, false)), ("10 MB".into(), "1023.9 MB".into()));
    }
}
