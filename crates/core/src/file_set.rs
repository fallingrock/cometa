//! Save related field files under their existing names. A reader uses the last
//! file (PDF or JSON) as the visibility point. The write lock is per folder.
//! A process exit can hide a set until recovery, but cannot leave a descriptor
//! next to new companion files. This is not a filesystem-wide transaction.
use crate::{cred, detect::manifest::sha256_file, update::sha256_hex};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io,
    path::Path,
};

const PENDING: &str = ".cometa-pending";
const LOCK: &str = ".cometa-write.lock";

/// The only two layouts written by Cometa. Never use a path supplied by
/// a recovery record without checking the entire group and its ordering.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Report,
    Sighting,
}

fn layout(names: &[&str]) -> io::Result<Group> {
    match names {
        ["track.geojson", "report.pdf"] => Ok(Group::Report),
        [image, mini, json] => {
            let id = json
                .strip_suffix(".json")
                .ok_or(io::ErrorKind::InvalidInput)?;
            if (3..=20).contains(&id.len())
                && id.bytes().all(|c| c.is_ascii_digit())
                && *image == format!("{id}.png")
                && *mini == format!("{id}-mini.png")
            {
                return Ok(Group::Sighting);
            }
            Err(io::ErrorKind::InvalidInput.into())
        }
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

pub fn check_path(path: &Path, directory: bool) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    if (directory && meta.is_dir()) || (!directory && meta.is_file()) {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

fn present(path: &Path, directory: bool) -> io::Result<bool> {
    match check_path(path, directory) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub fn pending(folder: &Path) -> io::Result<bool> {
    present(&folder.join(PENDING), true)
}

struct WriteLock(File);

impl Drop for WriteLock {
    fn drop(&mut self) {
        // Closing this descriptor alone may leave the lock held by a copy
        // inherited during a concurrent process launch. Finish the lock
        // explicitly at the end of the critical section, also on unwind.
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

fn lock(folder: &Path) -> io::Result<WriteLock> {
    check_path(folder, true)?;
    let path = folder.join(LOCK);
    present(&path, false)?;
    // Keep the inode stable for other processes. Never truncate this file.
    let f = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    fs2::FileExt::try_lock_exclusive(&f)?;
    Ok(WriteLock(f))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    name: String,
    next: String,
    previous: Option<String>,
}

fn checksum(path: &Path) -> io::Result<Option<String>> {
    if !present(path, false)? {
        return Ok(None);
    }
    sha256_file(path)
        .map(Some)
        .ok_or_else(|| io::ErrorKind::PermissionDenied.into())
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Cometa: inconsistent pending files",
    )
}

// An incoming file missing from staging has been installed. Put it back
// before restoring any old files. Repeating this after another interruption
// is safe. Never discard unknown files or a user edit made during recovery.
fn repair(folder: &Path, group: Group, resume: bool) -> io::Result<()> {
    let txn = folder.join(PENDING);
    let plan = txn.join("set-v1");
    check_path(&plan, false)?;
    if plan.metadata()?.len() > 2048 {
        return Err(invalid());
    }
    let members: Vec<Member> = serde_json::from_slice(&fs::read(&plan)?)?;
    let names: Vec<_> = members.iter().map(|m| m.name.as_str()).collect();
    if layout(&names)? != group {
        return Err(invalid());
    }
    check_contents(&txn, members.len())?;
    let mut installed = 0;
    for (i, m) in members.iter().enumerate() {
        let current = checksum(&folder.join(&m.name))?;
        let staged = checksum(&txn.join(format!("new-{i}")))?;
        let backup = checksum(&txn.join(format!("old-{i}")))?;
        let valid = if let Some(next) = staged {
            next == m.next
                && (backup.is_none() || current.is_none())
                && backup.or(current) == m.previous
        } else {
            installed += 1;
            current.as_ref() == Some(&m.next) && backup == m.previous
        };
        if !valid {
            return Err(invalid());
        }
    }
    // After a process exit, retain a complete installation. A first save
    // has no earlier copy, so finish the validated staged files in order.
    if resume && (installed == members.len() || members.iter().all(|m| m.previous.is_none())) {
        for (i, m) in members.iter().enumerate() {
            let new = txn.join(format!("new-{i}"));
            if present(&new, false)? {
                fs::rename(new, folder.join(&m.name))?;
            }
        }
        return retire(folder, members.len());
    }
    for (i, m) in members.iter().enumerate().rev() {
        let new = txn.join(format!("new-{i}"));
        if !present(&new, false)? {
            fs::rename(folder.join(&m.name), new)?;
        }
    }
    for (i, m) in members.iter().enumerate() {
        let old = txn.join(format!("old-{i}"));
        if present(&old, false)? {
            fs::rename(old, folder.join(&m.name))?;
        }
    }
    retire(folder, members.len())
}

fn check_contents(txn: &Path, count: usize) -> io::Result<()> {
    for entry in fs::read_dir(txn)? {
        let entry = entry?;
        check_path(&entry.path(), false)?;
        let name = entry.file_name();
        if name != "set-v1"
            && !(0..count).any(|i| {
                name == std::ffi::OsStr::new(&format!("old-{i}"))
                    || name == std::ffi::OsStr::new(&format!("new-{i}"))
            })
        {
            return Err(invalid());
        }
    }
    Ok(())
}

// One rename removes the recovery marker before any backup is deleted.
fn retire(folder: &Path, count: usize) -> io::Result<()> {
    check_contents(&folder.join(PENDING), count)?;
    let cleanup = tempfile::Builder::new()
        .prefix(".cometa-done-")
        .tempdir_in(folder)?;
    let done = cleanup.path().join("done");
    fs::rename(folder.join(PENDING), &done)?;
    // Remove only the known files. If a viewer has written anything else
    // into the directory, leave it in place instead of recursively deleting it.
    let parent = cleanup.keep();
    for i in 0..count {
        let _ = fs::remove_file(done.join(format!("old-{i}")));
        let _ = fs::remove_file(done.join(format!("new-{i}")));
    }
    let _ = fs::remove_file(done.join("set-v1"));
    let _ = fs::remove_dir(&done);
    let _ = fs::remove_dir(parent);
    Ok(())
}

/// Run only on a local mission folder, off the UI thread.
pub fn recover(folder: &Path, group: Group) -> io::Result<()> {
    if pending(folder)? {
        let _lock = lock(folder)?;
        if pending(folder)? {
            repair(folder, group, true)?;
        }
    }
    Ok(())
}

pub fn publish<const N: usize>(files: [(&Path, &[u8]); N]) -> io::Result<()> {
    publish_with(files, || Ok(()))
}

// The callback makes every interruption boundary testable on both platforms.
fn publish_with<const N: usize>(
    files: [(&Path, &[u8]); N],
    mut checkpoint: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let names = files.map(|(p, _)| p.file_name().and_then(|s| s.to_str()).unwrap_or_default());
    let group = layout(&names)?;
    let folder = files[0].0.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if files.iter().any(|(p, _)| p.parent() != Some(folder)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let _lock = lock(folder)?;
    if pending(folder)? {
        repair(folder, group, true)?;
    }
    let stage = tempfile::Builder::new()
        .prefix(".cometa-stage-")
        .tempdir_in(folder)?;
    let mut members = Vec::with_capacity(N);
    for (i, (path, data)) in files.iter().enumerate() {
        members.push(Member {
            name: names[i].into(),
            next: sha256_hex(data),
            previous: checksum(path)?,
        });
        cred::atomic_write(&stage.path().join(format!("new-{i}")), data)?;
    }
    cred::atomic_write(&stage.path().join("set-v1"), &serde_json::to_vec(&members)?)?;
    let txn = folder.join(PENDING);
    fs::rename(stage.path(), &txn)?;
    let _ = stage.keep();
    let result = (|| {
        checkpoint()?;
        for (i, (path, _)) in files.iter().enumerate().rev() {
            if members[i].previous.is_some() {
                fs::rename(path, txn.join(format!("old-{i}")))?;
                checkpoint()?;
            }
        }
        for (i, (path, _)) in files.iter().enumerate() {
            if present(path, false)? {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(txn.join(format!("new-{i}")), path)?;
            checkpoint()?;
        }
        retire(folder, N)
    })();
    if result.is_err() {
        repair(folder, group, false)?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::ErrorKind,
        panic::{catch_unwind, AssertUnwindSafe},
    };

    fn transitions<const N: usize>(names: [&str; N], group: Group) {
        for first_save in [true, false] {
            let steps = 1 + if first_save { N } else { 2 * N };
            for cut in 1..=steps {
                for interrupted in [false, true] {
                    let tmp = tempfile::tempdir().unwrap();
                    let root = tmp.path();
                    let paths = names.map(|n| root.join(n));
                    if !first_save {
                        publish(paths.each_ref().map(|p| (p.as_path(), b"old".as_slice())))
                            .unwrap();
                    }
                    let mut i = 0;
                    let result = catch_unwind(AssertUnwindSafe(|| {
                        publish_with(
                            paths.each_ref().map(|p| (p.as_path(), b"new".as_slice())),
                            || {
                                i += 1;
                                if i == cut {
                                    if interrupted {
                                        panic!("simulate process exit");
                                    }
                                    return Err(ErrorKind::PermissionDenied.into());
                                }
                                Ok(())
                            },
                        )
                    }));
                    assert_eq!(
                        i, cut,
                        "first_save={first_save}, interrupted={interrupted}, result={result:?}"
                    );
                    if interrupted {
                        assert!(result.is_err());
                        assert!(pending(root).unwrap());
                        // A visible descriptor always has its matching images or track.
                        if let Ok(visible) = fs::read(&paths[N - 1]) {
                            for p in &paths {
                                assert_eq!(fs::read(p).unwrap(), visible);
                            }
                        }
                    } else {
                        assert_eq!(
                            result.unwrap().unwrap_err().kind(),
                            ErrorKind::PermissionDenied
                        );
                        assert!(!pending(root).unwrap());
                    }
                    recover(root, group).unwrap();
                    recover(root, group).unwrap();
                    let expected = if interrupted && (first_save || cut == steps) {
                        Some(b"new")
                    } else if first_save {
                        None
                    } else {
                        Some(b"old")
                    };
                    for p in &paths {
                        assert_eq!(
                            fs::read(p).ok().as_deref(),
                            expected.map(|s| s.as_slice()),
                            "{first_save} {cut} {interrupted}"
                        );
                    }
                    assert!(!pending(root).unwrap());
                    publish(paths.each_ref().map(|p| (p.as_path(), b"retry".as_slice()))).unwrap();
                    for p in &paths {
                        assert_eq!(fs::read(p).unwrap(), b"retry");
                    }
                }
            }
        }
    }

    #[test]
    fn report_recovers_at_every_rename() {
        transitions(["track.geojson", "report.pdf"], Group::Report);
    }

    #[test]
    fn sighting_recovers_at_every_rename() {
        transitions(["001.png", "001-mini.png", "001.json"], Group::Sighting);
    }

    #[cfg(unix)]
    #[test]
    fn writer_releases_its_lock_even_if_a_descriptor_copy_is_still_open() {
        let tmp = tempfile::tempdir().unwrap();
        let held = lock(tmp.path()).unwrap();
        // A fork can retain an open file description until exec.
        let _copy = held.0.try_clone().unwrap();
        assert_eq!(
            lock(tmp.path()).err().unwrap().kind(),
            ErrorKind::WouldBlock
        );
        drop(held);
        let _next = lock(tmp.path()).unwrap();
    }

    #[test]
    fn a_second_writer_and_unexpected_files_cannot_discard_a_set() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let a = root.join("track.geojson");
        let b = root.join("report.pdf");
        let files = [
            (a.as_path(), b"track".as_slice()),
            (b.as_path(), b"PDF".as_slice()),
        ];
        let held = lock(root).unwrap();
        assert!(publish(files).is_err());
        assert!(!pending(root).unwrap());
        drop(held);
        let marker = root.join(PENDING).join("unrelated");
        assert!(publish_with(files, || fs::write(&marker, "keep")).is_err());
        assert!(recover(root, Group::Report).is_err());
        assert_eq!(fs::read(&marker).unwrap(), b"keep");
        fs::remove_file(marker).unwrap();
        assert!(recover(root, Group::Sighting).is_err());
        recover(root, Group::Report).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"track");
        assert_eq!(fs::read(&b).unwrap(), b"PDF");
    }

    #[test]
    fn recovery_never_overwrites_a_competing_edit_or_a_redirect() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let a = root.join("track.geojson");
        let b = root.join("report.pdf");
        let files = [
            (a.as_path(), b"track".as_slice()),
            (b.as_path(), b"PDF".as_slice()),
        ];
        let result = catch_unwind(|| {
            publish_with(files, || {
                if a.exists() {
                    panic!("interrupted");
                }
                Ok(())
            })
        });
        assert!(result.is_err());
        fs::write(&a, b"user edit").unwrap();
        assert!(recover(root, Group::Report).is_err());
        assert!(publish(files).is_err());
        assert_eq!(fs::read(&a).unwrap(), b"user edit");
        assert!(!b.exists());
        #[cfg(unix)]
        {
            fs::remove_file(&a).unwrap();
            let other = root.join("notes");
            fs::write(&other, b"track").unwrap();
            std::os::unix::fs::symlink(&other, &a).unwrap();
            assert!(recover(root, Group::Report).is_err());
            assert!(a.is_symlink());
            assert_eq!(fs::read(&other).unwrap(), b"track");
        }
    }
}
