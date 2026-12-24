//! Fingerprints of the exact bytes used for a review. Recheck on the export
//! worker, never on a paint or seek. No source path enters a saved journal.
use cometa_core::detect::manifest::sha256_observed;
use std::path::{Path, PathBuf};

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
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            Self::Unreadable => false,
            Self::Recorded { path, len, digest } => {
                // Stop even if a recorder is appending faster than we can read.
                let mut read = 0;
                let mut within = |n| {
                    read += n as u64;
                    read <= *len
                };
                path.metadata()
                    .is_ok_and(|m| m.is_file() && m.len() == *len)
                    && sha256_observed(path, &mut within).as_ref() == Some(digest)
            }
        }
    }
}
