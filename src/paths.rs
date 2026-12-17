//! Where Claude Code's live state and Switcheroo's sessions live.

use std::path::PathBuf;

use crate::fsutil::{read_optional, remove_optional, write_private};
use crate::keychain::Keychain;

/// The files that make up a session, by the name they are saved under.
pub const SESSION_FILES: [&str; 3] = [".credentials.json", ".claude.json", "settings.json"];

/// Where Claude Code keeps its OAuth credentials.
#[derive(Debug, PartialEq)]
pub enum Credentials {
    /// Linux: `.credentials.json` in the config dir.
    File(PathBuf),
    /// macOS: a Keychain item.
    Keychain(Keychain),
}

impl Credentials {
    pub fn read(&self) -> Result<Option<Vec<u8>>, String> {
        match self {
            Credentials::File(path) => read_optional(path),
            Credentials::Keychain(keychain) => keychain.read(),
        }
    }

    pub fn write(&self, bytes: &[u8]) -> Result<(), String> {
        match self {
            Credentials::File(path) => write_private(path, bytes),
            Credentials::Keychain(keychain) => keychain.write(bytes),
        }
    }

    pub fn remove(&self) -> Result<(), String> {
        match self {
            Credentials::File(path) => remove_optional(path),
            Credentials::Keychain(keychain) => keychain.remove(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Paths {
    pub credentials: Credentials,
    pub claude_json: PathBuf,
    pub settings: PathBuf,
    /// Switcheroo's own directory.
    pub store: PathBuf,
}

impl Paths {
    /// Resolves the paths from environment variables, read through `var`.
    /// `macos` selects the Keychain for credentials.
    pub fn from_env(var: impl Fn(&str) -> Option<String>, macos: bool) -> Result<Paths, String> {
        let set = |name: &str| var(name).filter(|value| !value.is_empty());
        let home = PathBuf::from(set("HOME").ok_or("HOME is not set")?);

        let (config_dir, claude_json) = match set("CLAUDE_CONFIG_DIR") {
            // Claude Code names its Keychain item differently for a custom
            // config dir; that naming is not supported yet.
            Some(_) if macos => {
                return Err("CLAUDE_CONFIG_DIR is not supported on macOS yet".into());
            }
            Some(dir) => {
                let dir = PathBuf::from(dir);
                let claude_json = dir.join(".claude.json");
                (dir, claude_json)
            }
            None => (home.join(".claude"), home.join(".claude.json")),
        };
        let credentials = if macos {
            let user = set("USER").ok_or("USER is not set")?;
            Credentials::Keychain(Keychain::claude_code(&user))
        } else {
            Credentials::File(config_dir.join(".credentials.json"))
        };
        let xdg_config = set("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".config"));

        Ok(Paths {
            credentials,
            claude_json,
            settings: config_dir.join("settings.json"),
            store: xdg_config.join("switcheroo"),
        })
    }

    /// Reads the live copy of a session file (one of `SESSION_FILES`).
    pub fn read_live(&self, file: &str) -> Result<Option<Vec<u8>>, String> {
        match file {
            ".credentials.json" => self.credentials.read(),
            ".claude.json" => read_optional(&self.claude_json),
            "settings.json" => read_optional(&self.settings),
            _ => unreachable!("not a session file: {file}"),
        }
    }

    /// Writes the live copy of a session file.
    pub fn write_live(&self, file: &str, bytes: &[u8]) -> Result<(), String> {
        match file {
            ".credentials.json" => self.credentials.write(bytes),
            ".claude.json" => write_private(&self.claude_json, bytes),
            "settings.json" => write_private(&self.settings, bytes),
            _ => unreachable!("not a session file: {file}"),
        }
    }

    /// Removes the live copy of a session file, if there is one.
    pub fn remove_live(&self, file: &str) -> Result<(), String> {
        match file {
            ".credentials.json" => self.credentials.remove(),
            ".claude.json" => remove_optional(&self.claude_json),
            "settings.json" => remove_optional(&self.settings),
            _ => unreachable!("not a session file: {file}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(vars: &[(&str, &str)], macos: bool) -> Result<Paths, String> {
        let var = |name: &str| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        };
        Paths::from_env(var, macos)
    }

    fn linux(vars: &[(&str, &str)]) -> Result<Paths, String> {
        resolve(vars, false)
    }

    #[test]
    fn defaults_to_home() {
        let paths = linux(&[("HOME", "/h")]).unwrap();
        assert_eq!(
            paths.credentials,
            Credentials::File("/h/.claude/.credentials.json".into())
        );
        assert_eq!(paths.claude_json, PathBuf::from("/h/.claude.json"));
        assert_eq!(paths.settings, PathBuf::from("/h/.claude/settings.json"));
        assert_eq!(paths.store, PathBuf::from("/h/.config/switcheroo"));
    }

    #[test]
    fn claude_config_dir_holds_all_three_files() {
        let paths = linux(&[("HOME", "/h"), ("CLAUDE_CONFIG_DIR", "/c")]).unwrap();
        assert_eq!(
            paths.credentials,
            Credentials::File("/c/.credentials.json".into())
        );
        assert_eq!(paths.claude_json, PathBuf::from("/c/.claude.json"));
        assert_eq!(paths.settings, PathBuf::from("/c/settings.json"));
    }

    #[test]
    fn xdg_config_home_is_used_only_when_absolute() {
        let paths = linux(&[("HOME", "/h"), ("XDG_CONFIG_HOME", "/x")]).unwrap();
        assert_eq!(paths.store, PathBuf::from("/x/switcheroo"));
        let paths = linux(&[("HOME", "/h"), ("XDG_CONFIG_HOME", "rel")]).unwrap();
        assert_eq!(paths.store, PathBuf::from("/h/.config/switcheroo"));
    }

    #[test]
    fn empty_values_count_as_unset() {
        assert!(linux(&[("HOME", "")]).is_err());
        let paths = linux(&[("HOME", "/h"), ("CLAUDE_CONFIG_DIR", "")]).unwrap();
        assert_eq!(paths.claude_json, PathBuf::from("/h/.claude.json"));
    }

    #[test]
    fn macos_keeps_credentials_in_the_users_keychain_item() {
        let paths = resolve(&[("HOME", "/Users/me"), ("USER", "me")], true).unwrap();
        assert_eq!(
            paths.credentials,
            Credentials::Keychain(Keychain::claude_code("me"))
        );
        assert_eq!(paths.claude_json, PathBuf::from("/Users/me/.claude.json"));
        assert_eq!(
            paths.settings,
            PathBuf::from("/Users/me/.claude/settings.json")
        );
    }

    #[test]
    fn macos_needs_user_and_refuses_claude_config_dir() {
        assert!(resolve(&[("HOME", "/h")], true).is_err());
        assert!(
            resolve(
                &[("HOME", "/h"), ("USER", "me"), ("CLAUDE_CONFIG_DIR", "/c")],
                true
            )
            .is_err()
        );
    }
}
