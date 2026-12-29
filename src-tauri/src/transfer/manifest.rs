//! The list of everything in a transfer, and its validation on the receiving side.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::filesystem::safe_path::{display_path, safe_name, safe_relative_path, UniquePaths};
use crate::filesystem::selection::{mime_type, too_large, Selection, MAX_FILES};
use crate::model::{EntryKind, Offer, OfferEntry};
use crate::transfer::checksum::hash_file;
use crate::transfer::progress::Meter;

/// Characters of a text item shown before the receiver accepts.
pub const PREVIEW_CHARS: usize = 2_000;

/// One file or text.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub mime: Option<String>,
    pub kind: EntryKind,
    pub preview: Option<String>,
}

/// The offer a sender makes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub transfer_id: String,
    pub entries: Vec<ManifestEntry>,
    pub folders: Vec<String>,
}

impl Manifest {
    /// Hashes every source and describes it. `meter` receives the reading progress.
    pub async fn build(transfer_id: String, selection: &Selection, meter: &mut Meter) -> Result<Self> {
        let mut entries = Vec::with_capacity(selection.sources.len());
        for (id, source) in (0u32..).zip(&selection.sources) {
            let name = source.relative_path.rsplit('/').next().unwrap_or_default().to_owned();
            meter.start_file(&name);
            let (sha256, size) = hash_file(&source.path, &name, |n| meter.add(n)).await?;
            if size != source.size {
                return Err(crate::error::ErrorCode::FileChanged.into());
            }
            meter.finish_file();
            let preview = match source.kind {
                EntryKind::Text => Some(read_preview(&source.path, &name).await?),
                EntryKind::File => None,
            };
            entries.push(ManifestEntry {
                id,
                mime: mime_type(&name),
                name,
                path: source.relative_path.clone(),
                size,
                sha256,
                kind: source.kind,
                preview,
            });
        }
        Ok(Self { transfer_id, entries, folders: selection.folders.clone() })
    }

    /// Checks a manifest from another device and replaces its paths by safe ones.
    pub fn validate(self, max_bytes: u64) -> Result<SafeManifest> {
        uuid::Uuid::parse_str(&self.transfer_id).map_err(|_| Error::protocol("invalid transfer ID"))?;
        if self.entries.len() > MAX_FILES || self.folders.len() > MAX_FILES {
            return Err(Error::protocol("too many entries"));
        }
        if self.entries.is_empty() && self.folders.is_empty() {
            return Err(Error::protocol("empty manifest"));
        }
        let mut unique = UniquePaths::default();
        let folders = self.folders.iter().map(|f| safe_relative_path(f)).collect::<Result<Vec<_>>>()?;
        folders.iter().for_each(|f| unique.reserve_folder(f));

        let mut paths = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            let path = safe_relative_path(&entry.path)?;
            if let Some(parent) = path.parent() {
                unique.reserve_folder(parent);
            }
            paths.push(path);
        }

        let mut total: u64 = 0;
        let mut entries = Vec::with_capacity(self.entries.len());
        for ((index, entry), path) in (0u32..).zip(self.entries).zip(paths) {
            if entry.id != index {
                return Err(Error::protocol("file IDs out of order"));
            }
            if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                return Err(Error::protocol("invalid checksum"));
            }
            total = total.checked_add(entry.size).ok_or_else(|| Error::protocol("size overflow"))?;
            entries.push(SafeEntry {
                id: index,
                path: unique.claim(path),
                size: entry.size,
                sha256: entry.sha256,
                mime: entry.mime.filter(|m| m.len() <= 128 && m.bytes().all(|b| b.is_ascii_graphic())),
                kind: entry.kind,
                preview: entry.preview.map(|p| p.chars().take(PREVIEW_CHARS).collect()),
            });
        }
        if total > max_bytes {
            return Err(too_large(total, max_bytes));
        }
        Ok(SafeManifest { transfer_id: self.transfer_id, entries, folders, total_bytes: total })
    }
}

/// A validated entry; `path` is relative and safe to create.
#[derive(Clone, Debug)]
pub struct SafeEntry {
    pub id: u32,
    pub path: PathBuf,
    pub size: u64,
    pub sha256: String,
    pub mime: Option<String>,
    pub kind: EntryKind,
    pub preview: Option<String>,
}

impl SafeEntry {
    /// The file name for display.
    pub fn name(&self) -> String {
        safe_name(&self.path.file_name().unwrap_or_default().to_string_lossy())
    }
}

/// A manifest that passed validation.
#[derive(Clone, Debug)]
pub struct SafeManifest {
    pub transfer_id: String,
    pub entries: Vec<SafeEntry>,
    pub folders: Vec<PathBuf>,
    pub total_bytes: u64,
}

impl SafeManifest {
    /// What the interface shows for approval.
    pub fn offer(&self) -> Offer {
        let text_count = self.entries.iter().filter(|e| e.kind == EntryKind::Text).count();
        Offer {
            entries: self
                .entries
                .iter()
                .map(|e| OfferEntry {
                    id: e.id,
                    name: e.name(),
                    path: display_path(&e.path),
                    size: e.size,
                    mime: e.mime.clone(),
                    kind: e.kind,
                    text_preview: e.preview.clone(),
                })
                .collect(),
            file_count: self.entries.len() - text_count,
            text_count,
            total_bytes: self.total_bytes,
        }
    }
}

async fn read_preview(path: &std::path::Path, name: &str) -> Result<String> {
    use tokio::io::AsyncReadExt;
    let file = tokio::fs::File::open(path).await.map_err(|e| Error::file(name, e))?;
    let mut bytes = Vec::new();
    // UTF-8 needs at most four bytes per character.
    file.take(PREVIEW_CHARS as u64 * 4).read_to_end(&mut bytes).await.map_err(|e| Error::file(name, e))?;
    Ok(String::from_utf8_lossy(&bytes).chars().take(PREVIEW_CHARS).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::filesystem::selection::collect;
    use crate::model::{Role, Session, HARD_MAX_BYTES};
    use crate::transfer::session::SessionView;

    fn entry(id: u32, path: &str, size: u64) -> ManifestEntry {
        ManifestEntry {
            id,
            name: "ignored".into(),
            path: path.into(),
            size,
            sha256: "0".repeat(64),
            mime: None,
            kind: EntryKind::File,
            preview: None,
        }
    }

    fn manifest(entries: Vec<ManifestEntry>) -> Manifest {
        Manifest { transfer_id: uuid::Uuid::new_v4().to_string(), entries, folders: vec![] }
    }

    #[tokio::test]
    async fn building_describes_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("d")).unwrap();
        std::fs::write(dir.path().join("d/page.html"), "abc").unwrap();
        let selection = collect(&[dir.path().join("d")]).unwrap();
        let view = SessionView::new(Session::new("t".into(), Role::Send));
        let mut meter = Meter::new(view, 1, 3);
        let built = Manifest::build(uuid::Uuid::new_v4().to_string(), &selection, &mut meter).await.unwrap();
        let entry = &built.entries[0];
        assert_eq!((entry.name.as_str(), entry.path.as_str(), entry.size), ("page.html", "d/page.html", 3));
        assert_eq!(entry.mime.as_deref(), Some("text/html"));
        assert!(entry.sha256.starts_with("ba7816bf"));
        assert!(built.validate(HARD_MAX_BYTES).is_ok());
    }

    #[test]
    fn hostile_manifests_are_refused() {
        let code = |m: Manifest| m.validate(HARD_MAX_BYTES).unwrap_err().code;
        assert_eq!(code(manifest(vec![])), ErrorCode::Protocol);
        assert_eq!(code(manifest(vec![entry(0, "../x", 1)])), ErrorCode::Protocol);
        assert_eq!(code(manifest(vec![entry(0, "/x", 1)])), ErrorCode::Protocol);
        assert_eq!(code(manifest(vec![entry(1, "x", 1)])), ErrorCode::Protocol);
        assert_eq!(code(manifest(vec![entry(0, "x", u64::MAX), entry(1, "y", 1)])), ErrorCode::Protocol);
        assert_eq!(code(manifest(vec![entry(0, "x", HARD_MAX_BYTES), entry(1, "y", 1)])), ErrorCode::TransferTooLarge);
        assert_eq!(code(Manifest { transfer_id: "../x".into(), ..manifest(vec![entry(0, "x", 1)]) }), ErrorCode::Protocol);
        assert_eq!(code(manifest(vec![ManifestEntry { sha256: "zz".into(), ..entry(0, "x", 1) }])), ErrorCode::Protocol);
        let folder = Manifest { folders: vec!["a/../..".into()], ..manifest(vec![entry(0, "x", 1)]) };
        assert_eq!(code(folder), ErrorCode::Protocol);
    }

    #[test]
    fn colliding_names_are_separated() {
        let safe = manifest(vec![entry(0, "a", 1), entry(1, "A", 1), entry(2, "b?", 1), entry(3, "b*", 1), entry(4, "a/c", 1)])
            .validate(HARD_MAX_BYTES)
            .unwrap();
        let paths: Vec<_> = safe.entries.iter().map(|e| display_path(&e.path)).collect();
        assert_eq!(paths, ["a (1)", "A (2)", "b_", "b_ (1)", "a/c"]);
    }
}
