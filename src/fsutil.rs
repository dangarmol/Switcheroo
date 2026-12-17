//! Small file helpers: private atomic writes and optional reads.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

fn describe(path: &Path, err: std::io::Error) -> String {
    format!("{}: {err}", path.display())
}

/// Reads a file, or `None` if it does not exist.
pub fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(describe(path, err)),
    }
}

/// Writes `bytes` to `path` with mode 0600, atomically: a reader sees either
/// the old file or the new one, never a partial write.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    fs::create_dir_all(parent).map_err(|err| describe(parent, err))?;

    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp)?;
        // `mode` only applies on creation; a leftover temp file may differ.
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|err| describe(path, err))
}

/// Removes a file if it exists.
pub fn remove_optional(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(describe(path, err)),
        _ => Ok(()),
    }
}

/// Creates a directory (and its parents) and makes it mode 0700.
pub fn create_private_dir(path: &Path) -> Result<(), String> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .and_then(|()| fs::set_permissions(path, fs::Permissions::from_mode(0o700)))
        .map_err(|err| describe(path, err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn write_private_creates_parents_with_mode_0600_and_no_temp_file() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("a/b/file.json");

        write_private(&path, b"one").unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"one");
        assert_eq!(mode(&path), 0o600);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn write_private_replaces_a_readable_file_and_tightens_its_mode() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("file.json");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        write_private(&path, b"new").unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn read_optional_and_remove_optional_accept_missing_files() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("missing");
        assert_eq!(read_optional(&path).unwrap(), None);
        remove_optional(&path).unwrap();

        fs::write(&path, "x").unwrap();
        assert_eq!(read_optional(&path).unwrap(), Some(b"x".to_vec()));
        remove_optional(&path).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn create_private_dir_sets_mode_0700_even_if_it_exists() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("a/b");
        fs::create_dir_all(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();

        create_private_dir(&path).unwrap();

        assert_eq!(mode(&path), 0o700);
    }
}
