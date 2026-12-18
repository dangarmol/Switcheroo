//! Claude Code's OAuth credentials in the macOS Keychain, through the
//! `security` tool that ships with macOS.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// Claude Code's Keychain item: generic password `service`, `account`.
#[derive(Debug, PartialEq)]
pub struct Keychain {
    pub program: PathBuf,
    pub service: String,
    pub account: String,
}

impl Keychain {
    /// The item Claude Code uses for `user` with the default config dir.
    pub fn claude_code(user: &str) -> Keychain {
        Keychain {
            program: PathBuf::from("security"),
            service: "Claude Code-credentials".into(),
            account: user.into(),
        }
    }

    fn command(&self, operation: &str) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args([operation, "-s", &self.service, "-a", &self.account])
            .stdin(Stdio::null());
        command
    }

    fn run(&self, mut command: Command) -> Result<Output, String> {
        command
            .output()
            .map_err(|err| format!("running {}: {err}", self.program.display()))
    }

    pub fn read(&self) -> Result<Option<Vec<u8>>, String> {
        let mut command = self.command("find-generic-password");
        command.arg("-w");
        let output = self.run(command)?;
        match output.status.code() {
            Some(0) => Ok(Some(decode_output(&output.stdout))),
            Some(NOT_FOUND) => Ok(None),
            _ => Err(failure("reading", &output)),
        }
    }

    /// Writes the secret through `security -i`, which reads the command from
    /// stdin, so the secret never shows up in the process list.
    pub fn write(&self, secret: &[u8]) -> Result<(), String> {
        let text =
            std::str::from_utf8(secret).map_err(|_| "the credentials are not text".to_string())?;
        if text.contains(['\n', '\r']) {
            return Err("the credentials contain a line break".into());
        }
        let line = format!(
            "add-generic-password -U -s {} -a {} -w {}\n",
            quote(&self.service),
            quote(&self.account),
            quote(text)
        );

        let mut child = Command::new(&self.program)
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| format!("running {}: {err}", self.program.display()))?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        stdin
            .write_all(line.as_bytes())
            .map_err(|err| format!("writing to the Keychain: {err}"))?;
        drop(stdin);
        let output = child
            .wait_with_output()
            .map_err(|err| format!("writing to the Keychain: {err}"))?;
        if !output.status.success() {
            return Err(failure("writing", &output));
        }

        // `security -i` can report success when the command inside failed.
        if self.read()?.as_deref() != Some(secret) {
            return Err("the Keychain did not keep the credentials".into());
        }
        Ok(())
    }

    pub fn remove(&self) -> Result<(), String> {
        let output = self.run(self.command("delete-generic-password"))?;
        match output.status.code() {
            Some(0) | Some(NOT_FOUND) => Ok(()),
            _ => Err(failure("removing", &output)),
        }
    }
}

/// `security`'s exit code for a missing item (errSecItemNotFound).
const NOT_FOUND: i32 = 44;

fn failure(action: &str, output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    format!(
        "{action} the Keychain item failed ({}): {}",
        output.status,
        stderr.trim()
    )
}

/// Quotes a value for `security -i`, whose parser follows shell double quotes.
fn quote(value: &str) -> String {
    let mut quoted = String::from("\"");
    for c in value.chars() {
        if matches!(c, '\\' | '"' | '$' | '`') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

/// `security -w` prints the secret and a newline, or the secret as hex when it
/// holds non-ASCII bytes. Claude Code's credentials are JSON, so output that is
/// hex only (and not `{...}`) is decoded.
fn decode_output(output: &[u8]) -> Vec<u8> {
    let output = output.strip_suffix(b"\n").unwrap_or(output);
    let is_hex =
        !output.is_empty() && output.len() % 2 == 0 && output.iter().all(u8::is_ascii_hexdigit);
    if !is_hex {
        return output.to_vec();
    }
    output
        .chunks(2)
        .map(|pair| {
            let digits = std::str::from_utf8(pair).expect("hex digits are ASCII");
            u8::from_str_radix(digits, 16).expect("checked hex digits")
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::sync::OnceLock;
    use tempfile::TempDir;

    /// A stand-in for macOS's `security`, enough for find, add (also through
    /// `-i`) and delete of generic passwords. The account is a directory: the
    /// item is a file in it, and every command line is logged to `argv.log`.
    const FAKE_SECURITY: &str = r#"#!/bin/sh
argv="$*"
if [ "$1" = "-i" ]; then read -r line; eval "set -- $line"; fi
op=$1; shift
s=; a=; w=; while [ $# -gt 0 ]; do
  case $1 in
    -s) s=$2; shift 2 ;;
    -a) a=$2; shift 2 ;;
    -w) if [ $# -ge 2 ]; then w=$2; shift 2; else shift; fi ;;
    *) shift ;;
  esac
done
echo "$argv" >> "$a/argv.log"
item="$a/item-$s"
case $op in
  find-generic-password) [ -f "$item" ] || exit 44; cat "$item"; echo ;;
  add-generic-password) printf '%s' "$w" > "$item" ;;
  delete-generic-password) [ -f "$item" ] || exit 44; rm "$item" ;;
  *) exit 1 ;;
esac
"#;

    /// Written by a child process: were it open for writing here while another
    /// test thread forks, running it could fail with ETXTBSY.
    fn fake_security() -> &'static Path {
        static SCRIPT: OnceLock<(TempDir, PathBuf)> = OnceLock::new();
        let (_dir, script) = SCRIPT.get_or_init(|| {
            let dir = TempDir::new().unwrap();
            let script = dir.path().join("security");
            let status = Command::new("sh")
                .args(["-c", r#"printf %s "$1" > "$2" && chmod 755 "$2""#, "sh"])
                .arg(FAKE_SECURITY)
                .arg(&script)
                .status()
                .unwrap();
            assert!(status.success());
            (dir, script)
        });
        script
    }

    /// A fake Keychain holding its item in `dir`.
    pub fn fake_keychain(dir: &Path) -> Keychain {
        Keychain {
            program: fake_security().to_path_buf(),
            service: "Claude Code-credentials".into(),
            account: dir.display().to_string(),
        }
    }

    const TRICKY: &str = r#"{"t":"$HOME `x` a\"b\\c'd \t","n":1}"#;

    #[test]
    fn round_trips_a_secret_without_putting_it_on_the_command_line() {
        let dir = TempDir::new().unwrap();
        let keychain = fake_keychain(dir.path());

        keychain.write(TRICKY.as_bytes()).unwrap();

        assert_eq!(keychain.read().unwrap(), Some(TRICKY.as_bytes().to_vec()));
        let argv = fs::read_to_string(dir.path().join("argv.log")).unwrap();
        assert!(!argv.contains("$HOME"), "{argv}");
    }

    #[test]
    fn write_replaces_an_existing_secret() {
        let dir = TempDir::new().unwrap();
        let keychain = fake_keychain(dir.path());
        keychain.write(b"{\"a\":1}").unwrap();
        keychain.write(b"{\"a\":2}").unwrap();
        assert_eq!(keychain.read().unwrap(), Some(b"{\"a\":2}".to_vec()));
    }

    #[test]
    fn missing_items_read_as_none_and_remove_quietly() {
        let dir = TempDir::new().unwrap();
        let keychain = fake_keychain(dir.path());
        assert_eq!(keychain.read().unwrap(), None);
        keychain.remove().unwrap();

        keychain.write(b"{}").unwrap();
        keychain.remove().unwrap();
        assert_eq!(keychain.read().unwrap(), None);
    }

    #[test]
    fn write_fails_when_the_secret_does_not_read_back() {
        let keychain = Keychain {
            program: PathBuf::from("true"),
            service: "s".into(),
            account: "a".into(),
        };
        assert!(keychain.write(b"{}").is_err());
    }

    #[test]
    fn secrets_with_line_breaks_are_refused() {
        let dir = TempDir::new().unwrap();
        let keychain = fake_keychain(dir.path());
        assert!(keychain.write(b"{\n}").is_err());
        assert_eq!(keychain.read().unwrap(), None);
    }

    #[test]
    fn hex_output_is_decoded() {
        assert_eq!(decode_output(b"{\"a\":1}\n"), b"{\"a\":1}".to_vec());
        // `security -w` prints secrets with non-ASCII bytes as hex.
        assert_eq!(
            decode_output(b"7b22c3a9227d\n"),
            "{\"é\"}".as_bytes().to_vec()
        );
        assert_eq!(decode_output(b"abc\n"), b"abc".to_vec());
    }
}
