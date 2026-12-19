//! End-to-end tests: run the real binary against a fake home directory.
//!
//! Linux only: on macOS the binary keeps credentials in the login Keychain,
//! which a fake home directory does not redirect, so these tests would touch
//! the real Claude Code login. The Keychain code is covered by unit tests
//! against a fake `security` tool.
#![cfg(target_os = "linux")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use tempfile::TempDir;

struct Env {
    dir: TempDir,
    claude_config_dir: Option<PathBuf>,
}

impl Env {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("home/.claude")).unwrap();
        Env {
            dir,
            claude_config_dir: None,
        }
    }

    fn with_claude_config_dir() -> Self {
        let mut env = Env::new();
        let cfg = env.home().join("cfg");
        fs::create_dir_all(&cfg).unwrap();
        env.claude_config_dir = Some(cfg);
        env
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn store(&self) -> PathBuf {
        self.home().join("xdg/switcheroo")
    }

    fn credentials(&self) -> PathBuf {
        match &self.claude_config_dir {
            Some(cfg) => cfg.join(".credentials.json"),
            None => self.home().join(".claude/.credentials.json"),
        }
    }

    fn claude_json(&self) -> PathBuf {
        match &self.claude_config_dir {
            Some(cfg) => cfg.join(".claude.json"),
            None => self.home().join(".claude.json"),
        }
    }

    fn settings(&self) -> PathBuf {
        match &self.claude_config_dir {
            Some(cfg) => cfg.join("settings.json"),
            None => self.home().join(".claude/settings.json"),
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_switcheroo"));
        cmd.args(args)
            .env_clear()
            .env("HOME", self.home())
            .env("XDG_CONFIG_HOME", self.home().join("xdg"))
            .stdin(Stdio::null());
        // Lets coverage tools count the binary's runs too.
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            cmd.env("LLVM_PROFILE_FILE", profile);
        }
        if let Some(cfg) = &self.claude_config_dir {
            cmd.env("CLAUDE_CONFIG_DIR", cfg);
        }
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn run_with_stdin(&self, args: &[&str], input: &str) -> Output {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that fails early exits without reading its input, and
        // writing to it then breaks the pipe.
        let written = child.stdin.take().unwrap().write_all(input.as_bytes());
        if let Err(err) = written {
            assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe, "{err}");
        }
        child.wait_with_output().unwrap()
    }

    /// Writes live files as if Claude Code had logged in to `account`.
    fn login(&self, account: &str, token: &str) {
        fs::write(
            self.credentials(),
            format!(
                r#"{{"claudeAiOauth":{{"accessToken":"{token}","refreshToken":"refresh-{token}"}}}}"#
            ),
        )
        .unwrap();
        fs::write(
            self.claude_json(),
            format!(
                r#"{{
  "numStartups": 3,
  "projects": {{"/work/{account}": {{"history": []}}}},
  "oauthAccount": {{"accountUuid": "uuid-{account}", "emailAddress": "{account}@example.com"}},
  "userID": "user-{account}"
}}"#
            ),
        )
        .unwrap();
        fs::write(
            self.settings(),
            format!(r#"{{"model":"opus","env":{{"MY_VAR":"{account}"}}}}"#),
        )
        .unwrap();
    }

    fn snapshot(&self) -> [Option<String>; 3] {
        [
            read(&self.credentials()),
            read(&self.claude_json()),
            read(&self.settings()),
        ]
    }
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&read(path).unwrap()).unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[track_caller]
fn assert_ok(out: &Output) {
    assert!(
        out.status.success(),
        "command failed\nstdout: {}\nstderr: {}",
        stdout(out),
        stderr(out)
    );
}

#[track_caller]
fn assert_fails(out: &Output) {
    assert_eq!(
        out.status.code(),
        Some(1),
        "expected exit code 1\nstdout: {}\nstderr: {}",
        stdout(out),
        stderr(out)
    );
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

// --- setup -----------------------------------------------------------------

#[test]
fn setup_saves_live_files_and_marks_session_live() {
    let env = Env::new();
    env.login("personal", "t1");

    assert_ok(&env.run(&["setup", "personal"]));

    let saved = env.store().join("sessions/personal");
    assert_eq!(
        read(&saved.join(".credentials.json")),
        read(&env.credentials())
    );
    assert_eq!(read(&saved.join(".claude.json")), read(&env.claude_json()));
    assert_eq!(read(&saved.join("settings.json")), read(&env.settings()));
    assert_eq!(stdout(&env.run(&["current"])).trim(), "personal");
}

#[test]
fn setup_twice_refuses() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));

    assert_fails(&env.run(&["setup", "other"]));
    assert!(!env.store().join("sessions/other").exists());
}

#[test]
fn commands_other_than_setup_require_setup() {
    let env = Env::new();
    env.login("personal", "t1");
    let before = env.snapshot();

    for args in [
        &["new", "work"][..],
        &["load", "work"],
        &["current"],
        &["remove", "work"],
    ] {
        let out = env.run(args);
        assert_fails(&out);
        assert!(stderr(&out).contains("setup"), "{args:?}: {}", stderr(&out));
    }
    assert_eq!(env.snapshot(), before);
}

#[test]
fn invalid_session_names_are_rejected() {
    let env = Env::new();
    env.login("personal", "t1");

    for name in [
        "../evil",
        "a/b",
        "",
        ".hidden",
        "way-too-long-name-for-a-session-xx",
    ] {
        let out = env.run(&["setup", name]);
        assert_fails(&out);
    }
    assert!(
        !env.store().join("sessions").exists()
            || fs::read_dir(env.store().join("sessions")).unwrap().count() == 0
    );
}

// --- new and load ----------------------------------------------------------

#[test]
fn new_logs_out_locally_and_keeps_settings_and_history() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));

    let out = env.run(&["new", "work"]);
    assert_ok(&out);
    assert!(stdout(&out).contains("/login"), "{}", stdout(&out));

    assert!(!env.credentials().exists());
    let claude = json(&env.claude_json());
    assert!(claude.get("oauthAccount").is_none());
    assert_eq!(claude["numStartups"], 3);
    assert!(claude["projects"].get("/work/personal").is_some());
    assert_eq!(json(&env.settings())["env"]["MY_VAR"], "personal");
    assert_eq!(stdout(&env.run(&["current"])).trim(), "work");
}

#[test]
fn load_swaps_sessions_byte_for_byte() {
    let env = Env::new();
    env.login("personal", "t1");
    let personal = env.snapshot();
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run(&["new", "work"]));
    env.login("work", "t2");
    let work = env.snapshot();

    let out = env.run(&["load", "personal"]);
    assert_ok(&out);
    assert!(stdout(&out).contains("Reload"), "{}", stdout(&out));
    assert_eq!(env.snapshot(), personal);
    assert_eq!(stdout(&env.run(&["current"])).trim(), "personal");

    assert_ok(&env.run(&["load", "work"]));
    assert_eq!(env.snapshot(), work);
}

#[test]
fn changes_made_while_live_survive_switching_away_and_back() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    // Claude Code refreshes the tokens while the session is live.
    env.login("personal", "t1-refreshed");
    let refreshed = env.snapshot();

    assert_ok(&env.run(&["new", "work"]));
    env.login("work", "t2");
    assert_ok(&env.run(&["load", "personal"]));

    assert_eq!(env.snapshot(), refreshed);
}

#[test]
fn files_missing_from_a_session_are_removed_on_load() {
    let env = Env::new();
    env.login("personal", "t1");
    fs::remove_file(env.settings()).unwrap();
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run(&["new", "work"]));
    env.login("work", "t2");

    assert_ok(&env.run(&["load", "personal"]));

    assert!(!env.settings().exists());
    assert!(env.credentials().exists());
}

#[test]
fn load_of_live_session_changes_nothing() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    let before = env.snapshot();

    let out = env.run(&["load", "personal"]);
    assert_ok(&out);
    assert!(stdout(&out).contains("already live"), "{}", stdout(&out));
    assert_eq!(env.snapshot(), before);
}

#[test]
fn load_of_unknown_session_changes_nothing() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    env.login("personal", "t1-refreshed");
    let before = env.snapshot();

    assert_fails(&env.run(&["load", "nope"]));
    assert_eq!(env.snapshot(), before);
    assert_eq!(stdout(&env.run(&["current"])).trim(), "personal");
}

#[test]
fn new_with_existing_name_refuses() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    let before = env.snapshot();

    assert_fails(&env.run(&["new", "personal"]));
    assert_eq!(env.snapshot(), before);
}

#[test]
fn malformed_claude_json_makes_new_change_nothing() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    fs::write(env.claude_json(), "{ not json").unwrap();
    let before = env.snapshot();

    assert_fails(&env.run(&["new", "work"]));
    assert_eq!(env.snapshot(), before);
    assert!(!env.store().join("sessions/work").exists());
    assert_eq!(stdout(&env.run(&["current"])).trim(), "personal");
}

// --- safety check ----------------------------------------------------------

#[test]
fn switching_refuses_when_another_account_was_logged_in_by_hand() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run(&["new", "work"]));
    env.login("work", "t2");
    assert_ok(&env.run(&["load", "personal"]));
    // Logged in to another account without switcheroo.
    env.login("stranger", "t3");
    let before = env.snapshot();

    for args in [&["load", "work"][..], &["new", "third"]] {
        let out = env.run(args);
        assert_fails(&out);
        assert!(
            stderr(&out).contains("stranger@example.com"),
            "{}",
            stderr(&out)
        );
        assert!(stderr(&out).contains("--force"), "{}", stderr(&out));
    }
    assert_eq!(env.snapshot(), before);

    assert_ok(&env.run(&["load", "work", "--force"]));
    assert_ok(&env.run(&["load", "personal"]));
    assert_eq!(env.snapshot(), before);
}

// --- DeepSeek --------------------------------------------------------------

#[test]
fn deepseek_session_round_trip() {
    let env = Env::new();
    env.login("personal", "t1");
    let personal = env.snapshot();
    assert_ok(&env.run(&["setup", "personal"]));

    let out = env.run_with_stdin(&["new", "ds", "--byok=deepseek"], "sk-secret-key\n");
    assert_ok(&out);
    assert!(!stdout(&out).contains("sk-secret-key"));
    assert!(!stderr(&out).contains("sk-secret-key"));

    assert!(!env.credentials().exists());
    let settings = json(&env.settings());
    assert_eq!(settings["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-secret-key");
    assert_eq!(
        settings["env"]["ANTHROPIC_BASE_URL"],
        "https://api.deepseek.com/anthropic"
    );
    assert_eq!(settings["env"]["ANTHROPIC_MODEL"], "deepseek-flash[1m]");
    assert_eq!(settings["env"]["MY_VAR"], "personal");
    assert_eq!(settings["model"], "opus");
    let deepseek = env.snapshot();

    assert_ok(&env.run(&["load", "personal"]));
    assert_eq!(env.snapshot(), personal);
    assert_ok(&env.run(&["load", "ds"]));
    assert_eq!(env.snapshot(), deepseek);
}

#[test]
fn deepseek_model_can_be_chosen_and_settings_are_created_when_missing() {
    let env = Env::new();
    env.login("personal", "t1");
    fs::remove_file(env.settings()).unwrap();
    assert_ok(&env.run(&["setup", "personal"]));

    assert_ok(&env.run_with_stdin(
        &["new", "ds", "--byok=deepseek", "--model", "deepseek-v4-pro"],
        "sk-key\n",
    ));

    let settings = json(&env.settings());
    assert_eq!(settings["env"]["ANTHROPIC_MODEL"], "deepseek-v4-pro");
    assert_eq!(
        settings["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL"],
        "deepseek-v4-pro"
    );
}

#[test]
fn new_oauth_session_after_deepseek_drops_deepseek_env() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run_with_stdin(&["new", "ds", "--byok=deepseek"], "sk-key\n"));

    assert_ok(&env.run(&["new", "work"]));

    assert_eq!(stdout(&env.run(&["current"])).trim(), "work");
    let settings = json(&env.settings());
    assert!(settings["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
    assert!(settings["env"].get("ANTHROPIC_BASE_URL").is_none());
    assert_eq!(settings["env"]["MY_VAR"], "personal");
}

#[test]
fn deepseek_without_a_key_changes_nothing() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    let before = env.snapshot();

    assert_fails(&env.run_with_stdin(&["new", "ds", "--byok=deepseek"], "\n"));
    assert_eq!(env.snapshot(), before);
    assert!(!env.store().join("sessions/ds").exists());
}

#[test]
fn byok_menu_without_a_terminal_lists_providers_and_changes_nothing() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    let before = env.snapshot();

    let out = env.run_with_stdin(&["new", "ds", "--byok"], "sk-key\n");
    assert_fails(&out);
    assert!(
        stderr(&out).contains("--byok=<provider>"),
        "{}",
        stderr(&out)
    );
    assert!(stderr(&out).contains("deepseek"), "{}", stderr(&out));
    assert_eq!(env.snapshot(), before);
    assert!(!env.store().join("sessions/ds").exists());
}

#[test]
fn unknown_provider_is_a_usage_error() {
    let env = Env::new();
    let out = env.run(&["new", "x", "--byok=nope"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn a_new_provider_session_drops_the_previous_providers_settings() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run_with_stdin(&["new", "ds", "--byok=deepseek"], "sk-ds\n"));

    assert_ok(&env.run_with_stdin(&["new", "z", "--byok=glm"], "sk-glm\n"));

    let settings = json(&env.settings());
    assert_eq!(
        settings["env"]["ANTHROPIC_BASE_URL"],
        "https://api.z.ai/api/anthropic"
    );
    assert_eq!(settings["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-glm");
    assert!(settings["env"].get("ANTHROPIC_MODEL").is_none());
    assert!(settings["env"].get("CLAUDE_CODE_EFFORT_LEVEL").is_none());
    assert_eq!(settings["env"]["MY_VAR"], "personal");
}

#[test]
fn anthropic_api_key_session() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));

    let out = env.run_with_stdin(&["new", "api", "--byok=anthropic"], "sk-ant-key\n");
    assert_ok(&out);
    assert!(
        stdout(&out).contains("Anthropic API key"),
        "{}",
        stdout(&out)
    );

    let settings = json(&env.settings());
    assert_eq!(settings["env"]["ANTHROPIC_API_KEY"], "sk-ant-key");
    assert!(settings["env"].get("ANTHROPIC_BASE_URL").is_none());
    let list = stdout(&env.run(&["list"]));
    assert!(
        list.contains("* api") && list.contains("Anthropic API key"),
        "{list}"
    );
}

// --- list, current, remove -------------------------------------------------

#[test]
fn list_shows_sessions_accounts_and_the_live_one() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run_with_stdin(&["new", "ds", "--byok=deepseek"], "sk-key\n"));
    assert_ok(&env.run(&["new", "work"]));
    env.login("work", "t2");
    assert_ok(&env.run(&["load", "personal"]));

    let out = env.run(&["list"]);
    assert_ok(&out);
    let lines: Vec<String> = stdout(&out).lines().map(str::to_owned).collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines[0].contains("ds") && lines[0].contains("DeepSeek"),
        "{lines:?}"
    );
    assert!(
        lines[1].starts_with('*') && lines[1].contains("personal@example.com"),
        "{lines:?}"
    );
    assert!(
        lines[2].contains("work@example.com") && !lines[2].starts_with('*'),
        "{lines:?}"
    );
}

#[test]
fn remove_deletes_other_sessions_but_not_the_live_one() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run(&["new", "work"]));

    assert_fails(&env.run(&["remove", "work"]));
    assert_fails(&env.run(&["remove", "nope"]));
    assert_ok(&env.run(&["remove", "personal"]));
    assert!(!env.store().join("sessions/personal").exists());
}

// --- files and environment -------------------------------------------------

#[test]
fn written_files_and_directories_are_private() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run(&["new", "work"]));
    env.login("work", "t2");
    assert_ok(&env.run(&["load", "personal"]));

    assert_eq!(mode(&env.store()), 0o700);
    for name in ["personal", "work"] {
        let dir = env.store().join("sessions").join(name);
        assert_eq!(mode(&dir), 0o700);
        for file in [".credentials.json", ".claude.json", "settings.json"] {
            assert_eq!(mode(&dir.join(file)), 0o600, "{name}/{file}");
        }
    }
    for live in [env.credentials(), env.claude_json(), env.settings()] {
        assert_eq!(mode(&live), 0o600, "{}", live.display());
    }
}

#[test]
fn claude_config_dir_is_respected() {
    let env = Env::with_claude_config_dir();
    env.login("personal", "t1");
    let personal = env.snapshot();
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run(&["new", "work"]));
    assert!(!env.credentials().exists());

    env.login("work", "t2");
    assert_ok(&env.run(&["load", "personal"]));
    assert_eq!(env.snapshot(), personal);
    assert!(!env.home().join(".claude.json").exists());
}

#[test]
fn version_help_and_usage_errors() {
    let env = Env::new();

    let out = env.run(&["--version"]);
    assert_ok(&out);
    assert!(stdout(&out).starts_with("switcheroo "));

    let out = env.run(&["--help"]);
    assert_ok(&out);
    assert!(stdout(&out).contains("setup"));

    for args in [
        &[][..],
        &["frobnicate"],
        &["load"],
        &["load", "a", "b"],
        &["new", "a", "--model", "x"],
    ] {
        let out = env.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

// --- completions -------------------------------------------------------------

/// What the shell's completer gets for `switcheroo <words>`, asked the way the
/// fish script asks (`COMPLETE=fish switcheroo -- switcheroo <words>`).
fn complete(env: &Env, words: &[&str]) -> Vec<String> {
    let mut args = vec!["--", "switcheroo"];
    args.extend(words);
    let out = env.command(&args).env("COMPLETE", "fish").output().unwrap();
    assert_ok(&out);
    stdout(&out)
        .lines()
        .map(|line| line.split('\t').next().unwrap().to_string())
        .collect()
}

#[test]
fn completion_scripts_are_printed_for_each_shell() {
    let env = Env::new();
    for shell in ["bash", "zsh", "fish"] {
        let out = env.command(&[]).env("COMPLETE", shell).output().unwrap();
        assert_ok(&out);
        assert!(stdout(&out).contains("switcheroo"), "{shell}");
    }
}

#[test]
fn completes_commands_and_options() {
    let env = Env::new();
    let commands = complete(&env, &["l"]);
    assert!(commands.contains(&"list".to_string()), "{commands:?}");
    assert!(commands.contains(&"load".to_string()), "{commands:?}");

    let options = complete(&env, &["new", "x", "--"]);
    assert!(options.contains(&"--byok".to_string()), "{options:?}");
    assert!(options.contains(&"--force".to_string()), "{options:?}");
}

#[test]
fn completes_provider_ids() {
    let env = Env::new();
    let providers = complete(&env, &["new", "x", "--byok="]);
    assert!(
        providers.contains(&"--byok=deepseek".to_string()),
        "{providers:?}"
    );
}

#[test]
fn completes_session_names_for_load_and_remove() {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run(&["new", "work"]));

    assert_eq!(complete_values(&env, &["load", ""]), ["personal", "work"]);
    assert_eq!(complete_values(&env, &["remove", "w"]), ["work"]);
}

#[test]
fn completes_no_session_names_before_setup() {
    let env = Env::new();
    assert!(complete_values(&env, &["load", ""]).is_empty());
}

/// Like `complete`, without the options offered next to the values.
fn complete_values(env: &Env, words: &[&str]) -> Vec<String> {
    let mut values = complete(env, words);
    values.retain(|value| !value.starts_with('-'));
    values
}

// --- self-hosted ---------------------------------------------------------------

/// A stand-in for llama-server: answers each GET by its path (query
/// included) and records it as "<path> <Authorization header>".
struct FakeServer {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl FakeServer {
    fn start(routes: &[(&str, &str)]) -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let routes: Vec<(String, String)> = routes
            .iter()
            .map(|(path, body)| (path.to_string(), body.to_string()))
            .collect();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                let mut auth = String::new();
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("Authorization: ") {
                        auth = value.trim().to_string();
                    }
                }
                log.lock().unwrap().push(format!("{path} {auth}"));
                let (status, body) = match routes.iter().find(|(route, _)| *route == path) {
                    Some((_, body)) => ("200 OK", body.as_str()),
                    None => ("404 Not Found", "{}"),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        FakeServer { url, requests }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

const ONE_MODEL: &str = r#"{"object":"list","data":[{"id":"qwen3-coder","object":"model"}]}"#;
const ROUTER: &str = r#"{"data":[
    {"id":"org/big:Q4","status":{"value":"loaded"}},
    {"id":"small","status":{"value":"unloaded"}}]}"#;
const PROPS: &str = r#"{"default_generation_settings":{"n_ctx":65536}}"#;
const MODEL_SLOTS: [&str; 6] = [
    "ANTHROPIC_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

/// A set-up environment logged in to "personal".
fn personal() -> Env {
    let env = Env::new();
    env.login("personal", "t1");
    assert_ok(&env.run(&["setup", "personal"]));
    env
}

#[test]
fn selfhosted_session_uses_the_servers_only_model() {
    let env = personal();
    let server = FakeServer::start(&[("/v1/models", ONE_MODEL), ("/props", PROPS)]);

    assert_ok(&env.run_with_stdin(&["new", "local", "--selfhosted", &server.url], "\n"));

    let settings = json(&env.settings());
    let vars = &settings["env"];
    assert_eq!(vars["ANTHROPIC_BASE_URL"], server.url.as_str());
    assert_eq!(vars["ANTHROPIC_AUTH_TOKEN"], "no-key");
    for slot in MODEL_SLOTS {
        assert_eq!(vars[slot], "qwen3-coder", "{slot}");
    }
    assert_eq!(vars["CLAUDE_CODE_AUTO_COMPACT_WINDOW"], "65536");
    assert_eq!(vars["MY_VAR"], "personal");
    assert!(!env.credentials().exists());
    assert_eq!(
        server.requests(),
        ["/v1/models Bearer no-key", "/props Bearer no-key"]
    );

    let list = stdout(&env.run(&["list"]));
    assert!(
        list.contains("Self-hosted: qwen3-coder at http://"),
        "{list}"
    );
}

#[test]
fn selfhosted_key_is_sent_to_the_server_and_never_printed() {
    let env = personal();
    let server = FakeServer::start(&[("/v1/models", ONE_MODEL), ("/props", PROPS)]);

    let out = env.run_with_stdin(&["new", "local", "--selfhosted", &server.url], "sk-local\n");
    assert_ok(&out);

    assert_eq!(
        json(&env.settings())["env"]["ANTHROPIC_AUTH_TOKEN"],
        "sk-local"
    );
    for request in server.requests() {
        assert!(request.ends_with(" Bearer sk-local"), "{request}");
    }
    assert!(!stdout(&out).contains("sk-local") && !stderr(&out).contains("sk-local"));
}

#[test]
fn selfhosted_reads_the_context_of_a_loaded_router_model() {
    let env = personal();
    let props = "/props?model=org%2Fbig%3AQ4&autoload=false";
    let server = FakeServer::start(&[("/v1/models", ROUTER), (props, PROPS)]);

    let args = [
        "new",
        "local",
        "--selfhosted",
        &server.url,
        "--model",
        "org/big:Q4",
    ];
    assert_ok(&env.run_with_stdin(&args, "\n"));

    let vars = &json(&env.settings())["env"];
    assert_eq!(vars["ANTHROPIC_MODEL"], "org/big:Q4");
    assert_eq!(vars["CLAUDE_CODE_AUTO_COMPACT_WINDOW"], "65536");
    assert_eq!(server.requests()[1], format!("{props} Bearer no-key"));
}

#[test]
fn selfhosted_never_asks_for_the_context_of_an_unloaded_model() {
    let env = personal();
    let server = FakeServer::start(&[("/v1/models", ROUTER)]);

    let args = [
        "new",
        "local",
        "--selfhosted",
        &server.url,
        "--model",
        "small",
    ];
    let out = env.run_with_stdin(&args, "\n");
    assert_ok(&out);

    let vars = &json(&env.settings())["env"];
    assert_eq!(vars["ANTHROPIC_MODEL"], "small");
    assert!(
        vars.get("CLAUDE_CODE_AUTO_COMPACT_WINDOW").is_none(),
        "{vars}"
    );
    assert_eq!(server.requests(), ["/v1/models Bearer no-key"]);
    assert!(stderr(&out).contains("context size"), "{}", stderr(&out));
}

#[test]
fn selfhosted_without_props_leaves_the_context_to_claude_code() {
    let env = personal();
    let server = FakeServer::start(&[("/v1/models", ONE_MODEL)]);

    assert_ok(&env.run_with_stdin(&["new", "local", "--selfhosted", &server.url], "\n"));

    let vars = &json(&env.settings())["env"];
    assert!(
        vars.get("CLAUDE_CODE_AUTO_COMPACT_WINDOW").is_none(),
        "{vars}"
    );
}

#[test]
fn selfhosted_with_several_models_and_no_terminal_lists_them() {
    let env = personal();
    let before = env.snapshot();
    let server = FakeServer::start(&[("/v1/models", ROUTER)]);

    let out = env.run_with_stdin(&["new", "local", "--selfhosted", &server.url], "\n");
    assert_fails(&out);
    let err = stderr(&out);
    assert!(
        err.contains("--model") && err.contains("org/big:Q4") && err.contains("small"),
        "{err}"
    );
    assert_eq!(env.snapshot(), before);
    assert!(!env.store().join("sessions/local").exists());
}

#[test]
fn selfhosted_model_must_be_on_the_server() {
    let env = personal();
    let before = env.snapshot();
    let server = FakeServer::start(&[("/v1/models", ONE_MODEL)]);

    let args = [
        "new",
        "local",
        "--selfhosted",
        &server.url,
        "--model",
        "nope",
    ];
    let out = env.run_with_stdin(&args, "\n");
    assert_fails(&out);
    assert!(stderr(&out).contains("qwen3-coder"), "{}", stderr(&out));
    assert_eq!(env.snapshot(), before);
}

#[test]
fn unreachable_selfhosted_server_changes_nothing() {
    let env = personal();
    let before = env.snapshot();
    // Nothing listens on port 1, and no other test can start to.
    let url = "http://127.0.0.1:1";

    let out = env.run_with_stdin(&["new", "local", "--selfhosted", url], "\n");
    assert_fails(&out);
    assert!(stderr(&out).contains(url), "{}", stderr(&out));
    assert_eq!(env.snapshot(), before);
    assert!(!env.store().join("sessions/local").exists());
}

#[test]
fn a_server_error_is_reported() {
    let env = personal();
    let server = FakeServer::start(&[]);

    let out = env.run_with_stdin(&["new", "local", "--selfhosted", &server.url], "wrong\n");
    assert_fails(&out);
    assert!(stderr(&out).contains("404"), "{}", stderr(&out));
}

// --- list --usage ----------------------------------------------------------

/// A `curl` that never touches the network: it logs each request and answers
/// with the files in its directory (the body, then the HTTP status on the last
/// line), or with a 401 when there is none.
struct FakeCurl {
    dir: PathBuf,
}

impl FakeCurl {
    fn new(env: &Env) -> Self {
        let dir = env.dir.path().join("curl");
        fs::create_dir_all(&dir).unwrap();
        let script = r#"#!/bin/sh
dir=${0%/*}
config=$(cat)
for url; do :; done
printf '%s\n%s\n' "$*" "$config" >> "$dir/log"
case $url in
*/usage) reply=usage-$(printf '%s\n' "$config" | sed -n 's/.*Bearer \([^"]*\)".*/\1/p') ;;
*) reply=renewal ;;
esac
if [ -f "$dir/offline" ]; then
    echo 'curl: (6) Could not resolve host' >&2
    exit 6
fi
if [ -f "$dir/$reply" ]; then cat "$dir/$reply"; else printf '{}\n401'; fi
"#;
        let path = dir.join("curl");
        // Written by a child process: were it open for writing here while
        // another test thread forks, running it could fail with ETXTBSY.
        let status = Command::new("sh")
            .args(["-c", r#"printf %s "$1" > "$2" && chmod 755 "$2""#, "sh"])
            .args([Path::new(script), &path])
            .status()
            .unwrap();
        assert!(status.success());
        FakeCurl { dir }
    }

    /// Answers usage requests made with `token`.
    fn usage(&self, token: &str, session: u32, weekly: u32) {
        fs::write(
            self.dir.join(format!("usage-{token}")),
            format!("{}\n200", usage_json(session, weekly)),
        )
        .unwrap();
    }

    fn renewal(&self, reply: &str) {
        self.renewal_status(200, reply);
    }

    fn renewal_status(&self, status: u16, reply: &str) {
        fs::write(self.dir.join("renewal"), format!("{reply}\n{status}")).unwrap();
    }

    fn offline(&self) {
        fs::write(self.dir.join("offline"), "").unwrap();
    }

    fn log(&self) -> String {
        read(&self.dir.join("log")).unwrap_or_default()
    }

    fn list_usage(&self, env: &Env) -> Output {
        let path = format!("{}:/usr/bin:/bin", self.dir.display());
        env.command(&["list", "--usage"])
            .env("PATH", path)
            .output()
            .unwrap()
    }
}

fn usage_json(session: u32, weekly: u32) -> String {
    format!(
        r#"{{"five_hour":{{"utilization":{session}.0,"resets_at":"2999-01-01T00:00:00+00:00"}},
"seven_day":{{"utilization":{weekly}.0,"resets_at":"2999-01-01T00:00:00+00:00"}}}}"#
    )
}

/// `work` saved with the given expiry and cached usage, `personal` live.
fn two_accounts(work_expires_at: u64) -> Env {
    let env = Env::new();
    env.login("personal", "live");
    assert_ok(&env.run(&["setup", "personal"]));
    let work = env.store().join("sessions/work");
    fs::create_dir_all(&work).unwrap();
    fs::write(
        work.join(".credentials.json"),
        format!(
            r#"{{"claudeAiOauth":{{"accessToken":"old","refreshToken":"refresh-old","expiresAt":{work_expires_at},"subscriptionType":"pro"}},"other":1}}"#
        ),
    )
    .unwrap();
    fs::write(
        work.join(".claude.json"),
        format!(
            r#"{{"oauthAccount":{{"accountUuid":"uuid-work","emailAddress":"work@example.com"}},
"cachedUsageUtilization":{{"fetchedAtMs":1000,"accountUuid":"uuid-work","utilization":{}}}}}"#,
            usage_json(31, 92)
        ),
    )
    .unwrap();
    env
}

const FAR_FUTURE: u64 = 32_000_000_000_000;

#[track_caller]
fn line_with<'a>(text: &'a str, needle: &str) -> &'a str {
    text.lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{text}"))
}

#[test]
fn list_usage_shows_live_numbers_for_every_login() {
    let env = two_accounts(FAR_FUTURE);
    let curl = FakeCurl::new(&env);
    curl.usage("live", 2, 46);
    curl.usage("old", 100, 14);

    let out = curl.list_usage(&env);

    assert_ok(&out);
    let text = stdout(&out);
    let live = line_with(&text, "personal@example.com");
    assert!(live.starts_with("* personal"), "{text}");
    assert!(live.contains("█░░░░░░░░░   2%") && live.contains("████░░░░░░  46%"));
    assert!(live.ends_with("  ✓ current"), "{text}");
    let work = line_with(&text, "work@example.com");
    assert!(work.contains("██████████ 100%") && work.contains("█░░░░░░░░░  14%"));
    assert_eq!(stderr(&out), "");
    assert!(
        !curl.log().contains("oauth/token"),
        "nothing needed renewal"
    );
}

#[test]
fn list_usage_renews_and_saves_an_expired_saved_login() {
    let env = two_accounts(1000);
    let curl = FakeCurl::new(&env);
    curl.usage("live", 2, 46);
    curl.usage("fresh", 0, 100);
    curl.renewal(r#"{"access_token":"fresh","refresh_token":"refresh-fresh","expires_in":28800}"#);
    let live = env.snapshot();

    let out = curl.list_usage(&env);

    assert_ok(&out);
    let text = stdout(&out);
    assert!(line_with(&text, "work@").contains("100%"));
    let path = env.store().join("sessions/work/.credentials.json");
    let saved = json(&path);
    assert_eq!(saved["claudeAiOauth"]["accessToken"], "fresh");
    assert_eq!(saved["claudeAiOauth"]["refreshToken"], "refresh-fresh");
    assert!(saved["claudeAiOauth"]["expiresAt"].as_u64().unwrap() > 1000);
    assert_eq!(saved["claudeAiOauth"]["subscriptionType"], "pro");
    assert_eq!(saved["other"], 1);
    assert_eq!(mode(&path), 0o600);
    assert_eq!(env.snapshot(), live, "the live login is untouched");
}

#[test]
fn tokens_stay_off_curls_command_line_and_out_of_the_output() {
    let env = two_accounts(1000);
    let curl = FakeCurl::new(&env);
    curl.renewal(r#"{"access_token":"fresh","refresh_token":"refresh-fresh","expires_in":28800}"#);

    let out = curl.list_usage(&env);

    let log = curl.log();
    let command_lines: Vec<&str> = log.lines().filter(|l| l.starts_with("--silent")).collect();
    assert_eq!(command_lines.len(), 3, "{log}");
    let shown = format!(
        "{}{}{}",
        command_lines.join("\n"),
        stdout(&out),
        stderr(&out)
    );
    for token in ["live", "refresh-old", "fresh"] {
        assert!(!shown.contains(token), "{token} in {shown}");
    }
}

#[test]
fn a_failed_renewal_keeps_the_login_and_shows_cached_numbers() {
    for reply in [None, Some("not json"), Some(r#"{"error":"invalid_grant"}"#)] {
        let env = two_accounts(1000);
        let curl = FakeCurl::new(&env);
        curl.usage("live", 2, 46);
        if let Some(reply) = reply {
            curl.renewal(reply);
        }
        let path = env.store().join("sessions/work/.credentials.json");
        let before = read(&path);

        let out = curl.list_usage(&env);

        assert_ok(&out);
        let text = stdout(&out);
        let work = line_with(&text, "work@");
        assert!(work.contains("92%") && work.ends_with(" old"), "{text}");
        assert!(stderr(&out).contains("work"), "{}", stderr(&out));
        assert_eq!(read(&path), before);
    }
}

/// The STATUS of the `work` session, whose login must stay as it was.
#[track_caller]
fn failed_status(env: &Env, curl: &FakeCurl) -> String {
    let path = env.store().join("sessions/work/.credentials.json");
    let before = read(&path);
    let out = curl.list_usage(env);
    assert_ok(&out);
    assert_eq!(read(&path), before);
    let text = stdout(&out);
    let work = line_with(&text, "work@");
    assert!(work.contains("92%"), "cached limits: {text}");
    let (status, age) = work
        .rsplit("  ")
        .next()
        .unwrap()
        .split_once(" · ")
        .unwrap_or_else(|| panic!("no age in {text}"));
    assert!(age.ends_with(" old"), "{text}");
    status.to_string()
}

#[test]
fn a_refused_renewal_means_logged_out() {
    for reply in [
        r#"{"error":"invalid_grant","error_description":"Refresh token not found"}"#,
        r#"{"error":{"type":"invalid_grant","message":"Refresh token not found"}}"#,
    ] {
        let env = two_accounts(1000);
        let curl = FakeCurl::new(&env);
        curl.renewal_status(400, reply);
        assert_eq!(failed_status(&env, &curl), "✗ logged out");
    }
}

#[test]
fn a_revoked_access_token_is_checked_by_renewing() {
    let env = two_accounts(FAR_FUTURE);
    let curl = FakeCurl::new(&env);
    curl.renewal_status(400, r#"{"error":"invalid_grant"}"#);
    assert_eq!(failed_status(&env, &curl), "✗ logged out");

    curl.renewal(r#"{"access_token":"fresh","refresh_token":"r2","expires_in":28800}"#);
    curl.usage("fresh", 0, 14);
    let text = stdout(&curl.list_usage(&env));
    let work = line_with(&text, "work@");
    assert!(
        work.contains("14%") && work.ends_with("  ✓ current"),
        "{text}"
    );
}

#[test]
fn being_unable_to_check_is_not_logged_out() {
    let env = two_accounts(1000);
    let curl = FakeCurl::new(&env);
    curl.renewal_status(429, r#"{"error":{"type":"rate_limit_error"}}"#);
    assert_eq!(failed_status(&env, &curl), "? too many requests");
    // A request the server does not understand says nothing about the login.
    curl.renewal_status(400, r#"{"error":"invalid_request"}"#);
    assert_eq!(failed_status(&env, &curl), "? error");
    curl.offline();
    assert_eq!(failed_status(&env, &curl), "? offline");
}

#[test]
fn a_session_without_a_login_is_logged_out() {
    let env = two_accounts(1000);
    fs::remove_file(env.store().join("sessions/work/.credentials.json")).unwrap();
    let curl = FakeCurl::new(&env);
    assert_eq!(failed_status(&env, &curl), "✗ logged out");
    assert!(!curl.log().contains("oauth/token"));
}

#[test]
fn the_live_logins_problems_are_shown() {
    let env = two_accounts(FAR_FUTURE);
    let curl = FakeCurl::new(&env);
    let text = stdout(&curl.list_usage(&env));
    assert!(line_with(&text, "personal@").ends_with("  ! login rejected"));

    fs::write(
        env.credentials(),
        r#"{"claudeAiOauth":{"accessToken":"live","refreshToken":"r","expiresAt":1000}}"#,
    )
    .unwrap();
    let text = stdout(&curl.list_usage(&env));
    assert!(line_with(&text, "personal@").ends_with("  ! login expired"));
}

#[test]
fn list_usage_never_renews_the_live_login() {
    let env = two_accounts(FAR_FUTURE);
    let expired = r#"{"claudeAiOauth":{"accessToken":"live","refreshToken":"r","expiresAt":1000}}"#;
    fs::write(env.credentials(), expired).unwrap();
    // A saved session holding the very same login must not renew it either.
    let work = env.store().join("sessions/work/.credentials.json");
    fs::write(&work, expired).unwrap();
    let curl = FakeCurl::new(&env);
    curl.renewal(r#"{"access_token":"fresh","refresh_token":"r2","expires_in":28800}"#);

    assert_ok(&curl.list_usage(&env));

    assert_eq!(curl.log(), "");
    assert_eq!(read(&env.credentials()).unwrap(), expired);
    assert_eq!(read(&work).unwrap(), expired);
}

/// Gives the live `.claude.json` usage that Claude Code fetched `age_ms` ago.
fn cache_live_usage(env: &Env, age_ms: u64, session: u32, weekly: u32) {
    let mut claude_json = json(&env.claude_json());
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    claude_json["cachedUsageUtilization"] = serde_json::from_str(&format!(
        r#"{{"fetchedAtMs":{},"accountUuid":"uuid-personal","utilization":{}}}"#,
        now_ms - age_ms,
        usage_json(session, weekly)
    ))
    .unwrap();
    fs::write(env.claude_json(), claude_json.to_string()).unwrap();
}

#[test]
fn the_live_login_uses_claude_codes_fresh_numbers() {
    // Claude Code asks for them itself, and the endpoint allows few requests.
    let env = two_accounts(FAR_FUTURE);
    let curl = FakeCurl::new(&env);
    curl.usage("live", 2, 46);
    curl.usage("old", 100, 14);
    cache_live_usage(&env, 3 * 60_000, 7, 58);

    let out = curl.list_usage(&env);

    assert_ok(&out);
    let text = stdout(&out);
    let live = line_with(&text, "personal@");
    assert!(live.contains("7%") && live.contains("58%"), "{text}");
    assert!(live.ends_with("  ✓ current · 3m old"), "{text}");
    assert_eq!(curl.log().matches("Bearer live").count(), 0);
    assert!(line_with(&text, "work@").contains("100%"), "{text}");
}

#[test]
fn the_live_login_asks_when_claude_codes_numbers_are_stale() {
    let env = two_accounts(FAR_FUTURE);
    let curl = FakeCurl::new(&env);
    curl.usage("live", 2, 46);
    cache_live_usage(&env, 10 * 60_000, 7, 58);

    let text = stdout(&curl.list_usage(&env));

    let live = line_with(&text, "personal@");
    assert!(
        live.contains("46%") && live.ends_with("  ✓ current"),
        "{text}"
    );
    assert_eq!(curl.log().matches("Bearer live").count(), 1);
}

#[test]
fn a_rate_limited_live_login_shows_claude_codes_numbers() {
    let env = two_accounts(FAR_FUTURE);
    let curl = FakeCurl::new(&env);
    fs::write(
        curl.dir.join("usage-live"),
        "{\"error\":{\"type\":\"rate_limit_error\"}}\n429",
    )
    .unwrap();
    cache_live_usage(&env, 20 * 60_000, 7, 58);

    let text = stdout(&curl.list_usage(&env));

    let live = line_with(&text, "personal@");
    assert!(live.contains("58%"), "{text}");
    assert!(live.ends_with("  ? too many requests · 20m old"), "{text}");
}

#[test]
fn list_usage_asks_nothing_for_api_key_sessions() {
    let env = Env::new();
    env.login("personal", "live");
    assert_ok(&env.run(&["setup", "personal"]));
    assert_ok(&env.run_with_stdin(&["new", "ds", "--byok=deepseek"], "sk-1\n"));
    let curl = FakeCurl::new(&env);
    curl.usage("live", 2, 46);

    let out = curl.list_usage(&env);

    assert_ok(&out);
    let text = stdout(&out);
    let cells: Vec<&str> = line_with(&text, "DeepSeek").split_whitespace().collect();
    assert_eq!(cells, ["*", "ds", "DeepSeek", "-", "-", "-"]);
    assert!(line_with(&text, "personal@").contains("46%"));
    assert_eq!(curl.log().matches("api/oauth/usage").count(), 1);
}

#[test]
fn list_usage_has_no_colours_outside_a_terminal() {
    let env = two_accounts(1000);
    let out = FakeCurl::new(&env).list_usage(&env);
    assert_ok(&out);
    assert!(!stdout(&out).contains('\x1b'), "{}", stdout(&out));
}

#[test]
fn plain_list_stays_offline() {
    let env = two_accounts(1000);
    let curl = FakeCurl::new(&env);
    let out = env
        .command(&["list"])
        .env("PATH", &curl.dir)
        .output()
        .unwrap();
    assert_ok(&out);
    assert_eq!(
        stdout(&out),
        "* personal  personal@example.com\n  work      work@example.com\n"
    );
    assert_eq!(curl.log(), "");
}
