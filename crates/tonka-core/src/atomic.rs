//! Writes that never leave a half-written file behind.
//!
//! Every change goes to a temporary file in the same folder and then replaces
//! the target with one rename, which is atomic on the platforms Tonka supports.
//! A reader sees the old bytes or the new ones, never a truncated file, and a
//! failure leaves the original untouched.
//!
//! Two rules matter for the callers:
//!
//! - A read-only file is refused before anything is created, so the attribute
//!   keeps meaning "do not touch" on every platform. On Unix a rename would
//!   replace it anyway because the folder is writable.
//! - `replace_if_unchanged` reads the file and refuses when it no longer holds
//!   what the caller read. The window between that check and the rename is as
//!   small as a rename allows; it never silently overwrites a foreign edit.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use tempfile::NamedTempFile;

/// Why `replace_if_unchanged` did not write.
#[derive(Debug)]
pub enum ReplaceError {
    /// The file no longer holds the bytes the caller expected.
    Changed,
    /// The read, the temporary file or the rename failed.
    Io(io::Error),
}

impl fmt::Display for ReplaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplaceError::Changed => f.write_str("the file changed since it was read"),
            ReplaceError::Io(err) => err.fmt(f),
        }
    }
}

impl From<io::Error> for ReplaceError {
    fn from(err: io::Error) -> ReplaceError {
        ReplaceError::Io(err)
    }
}

/// Replaces `path` with `bytes` through a temporary file in the same folder.
/// Keeps the permissions of the file it replaces; a new file is readable.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => Some(metadata),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    if let Some(metadata) = &metadata
        && metadata.permissions().readonly()
    {
        return Err(permission_denied());
    }
    let mut tmp = temporary(path)?;
    tmp.write_all(bytes)?;
    match metadata {
        Some(metadata) => fs::set_permissions(tmp.path(), metadata.permissions())?,
        // A new file should not be private to the user that created it.
        None => make_readable(tmp.path()),
    }
    tmp.persist(path).map_err(|err| err.error)?;
    Ok(())
}

/// Replaces `path` only when it still holds `expected`. `None` means the file
/// must not exist yet.
pub fn replace_if_unchanged(
    path: &Path,
    expected: Option<&[u8]>,
    bytes: &[u8],
) -> Result<(), ReplaceError> {
    let current = match fs::read(path) {
        Ok(current) => Some(current),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(ReplaceError::Io(err)),
    };
    if current.as_deref() != expected {
        return Err(ReplaceError::Changed);
    }
    replace(path, bytes).map_err(ReplaceError::Io)
}

/// Creates `path` with `bytes`, failing when it already exists. The name is
/// chosen by `persist_noclobber`, so two writers never share a file.
pub fn create_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = temporary(path)?;
    tmp.write_all(bytes)?;
    // Readable before the rename, so the file is never private even if the
    // process dies right after it appears.
    make_readable(tmp.path());
    match tmp.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(err) => Err(err.error),
    }
}

/// A temporary file next to `path`, so the rename stays on one file system.
fn temporary(path: &Path) -> io::Result<NamedTempFile> {
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    NamedTempFile::new_in(folder)
}

fn permission_denied() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "the file is read-only")
}

/// `NamedTempFile` creates 0600 files on Unix. Files Tonka writes are read by
/// people and tools other than the one that created them, so make them
/// group/world readable like a normal file created by `fs::write`.
#[cfg(unix)]
fn make_readable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o644));
}

#[cfg(not(unix))]
fn make_readable(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(path: &Path) -> Vec<u8> {
        fs::read(path).unwrap()
    }

    /// Files in the folder, so a leftover temporary is visible.
    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn replace_creates_a_missing_file_and_leaves_no_temporary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.txt");
        replace(&path, b"hello\n").unwrap();
        assert_eq!(read(&path), b"hello\n");
        assert_eq!(names(dir.path()), ["new.txt"]);
    }

    #[test]
    fn replace_swaps_the_bytes_and_leaves_no_temporary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, "old\n").unwrap();
        replace(&path, "new\n".as_bytes()).unwrap();
        assert_eq!(read(&path), b"new\n");
        assert_eq!(names(dir.path()), ["file.txt"]);
    }

    #[test]
    fn a_read_only_file_is_refused_and_keeps_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, "old\n").unwrap();
        let original = fs::metadata(&path).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&path, readonly).unwrap();

        let err = replace(&path, b"new\n").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(read(&path), b"old\n");

        fs::set_permissions(&path, original).unwrap();
    }

    #[test]
    fn a_foreign_edit_is_refused_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, "planned\n").unwrap();
        // Someone edits the file after the plan was made.
        fs::write(&path, "edited\n").unwrap();

        let err = replace_if_unchanged(&path, Some(b"planned\n"), b"tonka\n").unwrap_err();
        assert!(matches!(err, ReplaceError::Changed), "{err}");
        assert_eq!(read(&path), b"edited\n");
        assert_eq!(names(dir.path()), ["file.txt"]);
    }

    #[test]
    fn a_missing_file_is_replaced_only_when_that_was_expected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");

        replace_if_unchanged(&path, None, b"new\n").unwrap();
        assert_eq!(read(&path), b"new\n");

        // Now it exists, so "missing" is no longer true.
        let err = replace_if_unchanged(&path, None, b"again\n").unwrap_err();
        assert!(matches!(err, ReplaceError::Changed), "{err}");
        assert_eq!(read(&path), b"new\n");

        // And a file that disappeared is a change, not a silent create.
        fs::remove_file(&path).unwrap();
        let err = replace_if_unchanged(&path, Some(b"new\n"), b"again\n").unwrap_err();
        assert!(matches!(err, ReplaceError::Changed), "{err}");
        assert!(!path.exists());
    }

    #[test]
    fn create_new_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        create_new(&path, b"first\n").unwrap();
        let err = create_new(&path, b"second\n").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(read(&path), b"first\n");
        assert_eq!(names(dir.path()), ["file.txt"]);
    }

    #[cfg(unix)]
    #[test]
    fn replace_keeps_the_mode_of_the_file_it_replaces() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("script.sh");
        fs::write(&path, "old\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        replace(&path, b"new\n").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
    }
}
