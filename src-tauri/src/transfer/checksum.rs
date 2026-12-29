//! SHA-256 of files, computed while streaming.

use std::path::Path;

use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use crate::error::{Error, Result};

const BUFFER: usize = 1024 * 1024;

/// Formats bytes as lowercase hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
        // Writing to a String cannot fail.
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// Hashes a file and returns the digest and the number of bytes read.
pub async fn hash_file(path: &Path, name: &str, mut on_bytes: impl FnMut(u64)) -> Result<(String, u64)> {
    let mut file = tokio::fs::File::open(path).await.map_err(|e| Error::file(name, e))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; BUFFER];
    let mut total = 0;
    loop {
        let read = file.read(&mut buffer).await.map_err(|e| Error::file(name, e))?;
        if read == 0 {
            return Ok((hex(&hasher.finalize()), total));
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
        on_bytes(read as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn matches_known_digests() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x");
        std::fs::write(&path, "abc").unwrap();
        let mut seen = 0;
        let (digest, size) = hash_file(&path, "x", |n| seen += n).await.unwrap();
        assert_eq!(digest, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!((size, seen), (3, 3));

        std::fs::write(&path, "").unwrap();
        let (digest, _) = hash_file(&path, "x", |_| {}).await.unwrap();
        assert_eq!(digest, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }
}
