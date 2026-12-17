//! End-to-end tests: run the real binary against a fake home directory.
//!
//! Linux only: on macOS the binary keeps credentials in the login Keychain,
//! which a fake home directory does not redirect, so these tests would touch
//! the real Claude Code login. The Keychain code is covered by unit tests
//! against a fake `security` tool.
#![cfg(target_os = "linux")]

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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
