//! Fingerprints of the exact bytes used for a review. Recheck on the export
//! worker, never on a paint or seek. No source path enters a saved journal.
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub(crate) enum SourceFile {
    Recorded {
        path: PathBuf,
        len: u64,
        digest: String,
    },
    Missing(PathBuf), // Legacy video with no timeline.
    Unreadable,
}

impl SourceFile {
    pub(super) fn recorded(path: &Path, len: u64, digest: String) -> Self {
        Self::Recorded {
            path: path.to_owned(),
            len,
            digest,
        }
    }

    pub(crate) fn is_current(&self) -> bool {
        match self {
            Self::Missing(path) => path
                .symlink_metadata()
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
            Self::Unreadable => false,
            Self::Recorded { path, len, digest } => {
                if !path
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() == *len)
                {
                    return false;
                }
                let Ok(file) = File::open(path) else {
                    return false;
                };
                let mut hash = Sha256::new();
                // Stop even if a recorder is appending faster than we can read.
                let mut input = file.take(len.saturating_add(1));
                io::copy(&mut input, &mut hash).is_ok_and(|n| n == *len)
                    && format!("{:x}", hash.finalize()) == *digest
            }
        }
    }
}
