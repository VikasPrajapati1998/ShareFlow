//! Turns paths from another device into paths that are safe to create here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::error::{Error, ErrorCode, Result};

const MAX_PATH_BYTES: usize = 4096;
const MAX_DEPTH: usize = 64;
const MAX_NAME_BYTES: usize = 240;

/// Checks a relative path with `/` separators and makes every part valid on all systems.
///
/// Absolute paths, `..`, `.` and empty parts are refused, because an honest sender never
/// produces them. Characters that some system does not allow, or that can disguise a name,
/// are replaced. The result has only normal components.
pub fn safe_relative_path(raw: &str) -> Result<PathBuf> {
    let refuse = || {
        Error::new(ErrorCode::Protocol, "The other computer sent an unsafe file name, so the transfer was stopped.")
    };
    if raw.is_empty() || raw.len() > MAX_PATH_BYTES || raw.contains('\0') {
        return Err(refuse());
    }
    let mut path = PathBuf::new();
    for (depth, part) in raw.split('/').enumerate() {
        if depth >= MAX_DEPTH || matches!(part, "" | "." | "..") {
            return Err(refuse());
        }
        path.push(safe_name(part));
    }
    Ok(path)
}

/// Makes a single file or folder name valid on Windows, Linux and macOS.
pub fn safe_name(raw: &str) -> String {
    let replaced: String = raw.chars().map(|c| if is_unsafe(c) { '_' } else { c }).collect();
    // Windows drops trailing dots and spaces, which would change the name silently.
    let mut name = replaced.trim_end_matches(['.', ' ']).to_owned();
    if is_reserved(&name) {
        name.insert(0, '_');
    }
    if name.is_empty() {
        name.push('_');
    }
    shorten(name)
}

/// The text form of a safe relative path, with `/` separators.
pub fn display_path(path: &Path) -> String {
    path.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// Hands out paths that differ from each other also on case-insensitive filesystems.
#[derive(Default)]
pub struct UniquePaths {
    used: HashSet<String>,
    /// The next number to try per path, so that many equal names stay fast.
    next: HashMap<String, u32>,
}

impl UniquePaths {
    /// Reserves the path of a folder, so that no file takes its name.
    pub fn reserve_folder(&mut self, folder: &Path) {
        for part in folder.ancestors().filter(|p| !p.as_os_str().is_empty()) {
            self.used.insert(key(part));
        }
    }

    /// Returns `path`, or a numbered variant if it is taken.
    pub fn claim(&mut self, path: PathBuf) -> PathBuf {
        let base = key(&path);
        if self.used.insert(base.clone()) {
            return path;
        }
        let next = self.next.entry(base).or_insert(1);
        loop {
            let candidate = numbered(&path, *next);
            *next += 1;
            if self.used.insert(key(&candidate)) {
                return candidate;
            }
        }
    }
}

/// `folder/name.ext` becomes `folder/name (number).ext`.
pub fn numbered(path: &Path, number: u32) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = match path.extension() {
        Some(extension) => format!("{stem} ({number}).{}", extension.to_string_lossy()),
        None => format!("{stem} ({number})"),
    };
    path.with_file_name(name)
}

fn key(path: &Path) -> String {
    display_path(path).to_lowercase()
}

fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/')
        // Invisible characters and direction overrides can make "exe.txt" out of "txt.exe".
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

fn is_reserved(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let Some(rest) = base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT")) else {
        return false;
    };
    let mut rest = rest.chars();
    matches!((rest.next(), rest.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
}

fn shorten(name: String) -> String {
    if name.len() <= MAX_NAME_BYTES {
        return name;
    }
    let extension = Path::new(&name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .filter(|e| e.len() <= 32)
        .unwrap_or_default();
    let mut end = MAX_NAME_BYTES - extension.len();
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", &name[..end])
}

#[cfg(test)]
mod tests {
    use std::path::Component;

    use super::*;

    #[test]
    fn ordinary_paths_are_kept() {
        for path in ["a.txt", "Photos/2024/été 1.jpg", ".gitignore", "a..b/c...d", "日本語.txt"] {
            assert_eq!(display_path(&safe_relative_path(path).unwrap()), path);
        }
    }

    #[test]
    fn traversal_and_absolute_paths_are_refused() {
        for path in ["", "..", "../x", "a/../../x", "a/..", "./x", "/etc/passwd", "//host/share", "a//b", "a/", "a\0b"] {
            assert_eq!(safe_relative_path(path).unwrap_err().code, ErrorCode::Protocol, "{path:?}");
        }
        assert!(safe_relative_path(&"a/".repeat(100)).is_err());
    }

    #[test]
    fn windows_tricks_become_plain_names() {
        for (raw, safe) in [
            ("..\\..\\evil.exe", ".._.._evil.exe"),
            ("C:\\Windows\\x", "C__Windows_x"),
            ("C:x", "C_x"),
            ("file.txt:stream", "file.txt_stream"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1.log", "_com1.log"),
            ("COM10", "COM10"),
            ("name. . ", "name"),
            ("...", "_"),
            ("photo\u{202E}gpj.exe", "photo_gpj.exe"),
        ] {
            assert_eq!(display_path(&safe_relative_path(raw).unwrap()), safe, "{raw:?}");
        }
    }

    #[test]
    fn results_only_have_normal_components() {
        for raw in ["C:", "C:/x", "\\\\?\\C:\\x", "\\\\server\\share\\x", ".. /x", ". /x"] {
            let path = safe_relative_path(raw).unwrap();
            assert!(path.components().all(|c| matches!(c, Component::Normal(_))), "{raw:?} gave {path:?}");
        }
    }

    #[test]
    fn long_names_keep_their_extension() {
        let name = safe_name(&format!("{}.pdf", "é".repeat(300)));
        assert!(name.len() <= MAX_NAME_BYTES && name.ends_with(".pdf"));
    }

    #[test]
    fn duplicates_are_numbered_ignoring_case() {
        let mut paths = UniquePaths::default();
        paths.reserve_folder(Path::new("docs/sub"));
        let mut claim = |p: &str| display_path(&paths.claim(PathBuf::from(p)));
        assert_eq!(claim("a.txt"), "a.txt");
        assert_eq!(claim("A.txt"), "A (1).txt");
        assert_eq!(claim("a.txt"), "a (2).txt");
        assert_eq!(claim("docs"), "docs (1)");
    }
}
