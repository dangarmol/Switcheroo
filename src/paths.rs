//! Where Claude Code's live files and Switcheroo's sessions live.

use std::path::PathBuf;

/// The files that make up a session, by the name they are saved under.
pub const SESSION_FILES: [&str; 3] = [".credentials.json", ".claude.json", "settings.json"];

#[derive(Debug, PartialEq)]
pub struct Paths {
    /// Claude Code's live files, in the order of `SESSION_FILES`.
    pub live: [PathBuf; 3],
    /// Switcheroo's own directory.
    pub store: PathBuf,
}

impl Paths {
    /// Resolves the paths from environment variables, read through `var`.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Result<Paths, String> {
        let set = |name: &str| var(name).filter(|value| !value.is_empty());
        let home = set("HOME").ok_or("HOME is not set")?;
        let home = PathBuf::from(home);

        let (config_dir, claude_json) = match set("CLAUDE_CONFIG_DIR") {
            Some(dir) => {
                let dir = PathBuf::from(dir);
                let claude_json = dir.join(".claude.json");
                (dir, claude_json)
            }
            None => (home.join(".claude"), home.join(".claude.json")),
        };
        let xdg_config = set("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".config"));

        Ok(Paths {
            live: [
                config_dir.join(".credentials.json"),
                claude_json,
                config_dir.join("settings.json"),
            ],
            store: xdg_config.join("switcheroo"),
        })
    }

    pub fn credentials(&self) -> &PathBuf {
        &self.live[0]
    }

    pub fn claude_json(&self) -> &PathBuf {
        &self.live[1]
    }

    pub fn settings(&self) -> &PathBuf {
        &self.live[2]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(vars: &[(&str, &str)]) -> Result<Paths, String> {
        Paths::from_env(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        })
    }

    #[test]
    fn defaults_to_home() {
        let paths = resolve(&[("HOME", "/h")]).unwrap();
        assert_eq!(
            paths.credentials(),
            &PathBuf::from("/h/.claude/.credentials.json")
        );
        assert_eq!(paths.claude_json(), &PathBuf::from("/h/.claude.json"));
        assert_eq!(paths.settings(), &PathBuf::from("/h/.claude/settings.json"));
        assert_eq!(paths.store, PathBuf::from("/h/.config/switcheroo"));
    }

    #[test]
    fn claude_config_dir_holds_all_three_files() {
        let paths = resolve(&[("HOME", "/h"), ("CLAUDE_CONFIG_DIR", "/c")]).unwrap();
        assert_eq!(paths.credentials(), &PathBuf::from("/c/.credentials.json"));
        assert_eq!(paths.claude_json(), &PathBuf::from("/c/.claude.json"));
        assert_eq!(paths.settings(), &PathBuf::from("/c/settings.json"));
    }

    #[test]
    fn xdg_config_home_is_used_only_when_absolute() {
        let paths = resolve(&[("HOME", "/h"), ("XDG_CONFIG_HOME", "/x")]).unwrap();
        assert_eq!(paths.store, PathBuf::from("/x/switcheroo"));
        let paths = resolve(&[("HOME", "/h"), ("XDG_CONFIG_HOME", "rel")]).unwrap();
        assert_eq!(paths.store, PathBuf::from("/h/.config/switcheroo"));
    }

    #[test]
    fn empty_values_count_as_unset() {
        assert!(resolve(&[("HOME", "")]).is_err());
        let paths = resolve(&[("HOME", "/h"), ("CLAUDE_CONFIG_DIR", "")]).unwrap();
        assert_eq!(paths.claude_json(), &PathBuf::from("/h/.claude.json"));
    }
}
