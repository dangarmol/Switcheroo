//! Saved sessions: one directory per session holding copies of the live files.

use std::fs;
use std::path::PathBuf;

use crate::fsutil::{create_private_dir, read_optional, remove_optional, write_private};
use crate::paths::{Paths, SESSION_FILES};

pub struct Store {
    root: PathBuf,
}

/// Session names are short and safe to use as a directory name.
pub fn validate_name(name: &str) -> Result<(), String> {
    let valid = (1..=32).contains(&name.len())
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valid {
        Ok(())
    } else {
        Err(format!(
            "invalid session name {name:?}: use 1 to 32 letters, digits, - or _"
        ))
    }
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    fn active_file(&self) -> PathBuf {
        self.root.join("active")
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.root.join("sessions").join(name)
    }

    pub fn is_set_up(&self) -> bool {
        self.active_file().exists()
    }

    /// The live session's name.
    pub fn active(&self) -> Result<String, String> {
        match read_optional(&self.active_file())? {
            Some(bytes) => Ok(String::from_utf8_lossy(&bytes).trim().to_string()),
            None => Err("not set up yet: run `switcheroo setup <name>` first".into()),
        }
    }

    pub fn set_active(&self, name: &str) -> Result<(), String> {
        create_private_dir(&self.root)?;
        write_private(&self.active_file(), format!("{name}\n").as_bytes())
    }

    pub fn exists(&self, name: &str) -> bool {
        self.dir(name).is_dir()
    }

    /// Session names, sorted.
    pub fn list(&self) -> Result<Vec<String>, String> {
        let dir = self.root.join("sessions");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(format!("{}: {err}", dir.display())),
        };
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        Ok(names)
    }

    /// One saved file of a session, by its name in `SESSION_FILES`.
    pub fn file(&self, name: &str, file: &str) -> Result<Option<Vec<u8>>, String> {
        read_optional(&self.dir(name).join(file))
    }

    /// Replaces one saved file of a session.
    pub fn write_file(&self, name: &str, file: &str, bytes: &[u8]) -> Result<(), String> {
        write_private(&self.dir(name).join(file), bytes)
    }

    /// Creates an empty session.
    pub fn create(&self, name: &str) -> Result<(), String> {
        create_private_dir(&self.root)?;
        create_private_dir(&self.dir(name))
    }

    /// Copies the live files into session `name`; a missing live file is
    /// removed from the session.
    pub fn save_live(&self, name: &str, paths: &Paths) -> Result<(), String> {
        self.create(name)?;
        let dir = self.dir(name);
        for file in SESSION_FILES {
            match paths.read_live(file)? {
                Some(bytes) => write_private(&dir.join(file), &bytes)?,
                None => remove_optional(&dir.join(file))?,
            }
        }
        Ok(())
    }

    /// Copies session `name` over the live files; a file missing from the
    /// session is removed from the live files.
    pub fn restore(&self, name: &str, paths: &Paths) -> Result<(), String> {
        let dir = self.dir(name);
        for file in SESSION_FILES {
            match read_optional(&dir.join(file))? {
                Some(bytes) => paths.write_live(file, &bytes)?,
                None => paths.remove_live(file)?,
            }
        }
        Ok(())
    }

    pub fn remove(&self, name: &str) -> Result<(), String> {
        let dir = self.dir(name);
        fs::remove_dir_all(&dir).map_err(|err| format!("{}: {err}", dir.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keychain::tests::fake_keychain;
    use crate::paths::Credentials;
    use tempfile::TempDir;

    #[test]
    fn sessions_round_trip_through_the_keychain() {
        let dir = TempDir::new().unwrap();
        let keychain = fake_keychain(dir.path());
        let paths = Paths {
            credentials: Credentials::Keychain(keychain),
            claude_json: dir.path().join(".claude.json"),
            settings: dir.path().join("settings.json"),
            store: dir.path().join("store"),
        };
        let store = Store::new(paths.store.clone());
        paths.credentials.write(br#"{"token":"one"}"#).unwrap();
        fs::write(&paths.claude_json, "{}").unwrap();

        store.save_live("one", &paths).unwrap();
        store.create("empty").unwrap();
        store.restore("empty", &paths).unwrap();
        assert_eq!(paths.credentials.read().unwrap(), None);
        assert!(!paths.claude_json.exists());

        store.restore("one", &paths).unwrap();
        assert_eq!(
            paths.credentials.read().unwrap(),
            Some(br#"{"token":"one"}"#.to_vec())
        );
        assert_eq!(
            store.file("one", ".credentials.json").unwrap(),
            Some(br#"{"token":"one"}"#.to_vec())
        );
    }

    #[test]
    fn accepts_simple_names() {
        for name in ["personal", "work-2", "deep_seek", "A", &"x".repeat(32)] {
            assert!(validate_name(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn rejects_unsafe_names() {
        for name in [
            "",
            "..",
            "../x",
            "a/b",
            ".hidden",
            "-flag",
            "sp ace",
            "é",
            &"x".repeat(33),
        ] {
            assert!(validate_name(name).is_err(), "{name}");
        }
    }
}
