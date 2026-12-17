//! The few edits inside Claude Code's files: logging out locally, the DeepSeek
//! `env` keys, and reading the account for display and the safety check.

use serde_json::{Map, Value, json};

pub const DEEPSEEK_BASE_URL: &str = "https://api.deepseek.com/anthropic";
pub const DEEPSEEK_DEFAULT_MODEL: &str = "deepseek-chat";

/// The `env` keys a DeepSeek session sets, and an OAuth session must not have.
const DEEPSEEK_ENV_KEYS: [&str; 6] = [
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "API_TIMEOUT_MS",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
];

fn parse_object(text: &[u8], what: &str) -> Result<Map<String, Value>, String> {
    match serde_json::from_slice(text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(format!("{what} is not a JSON object")),
        Err(err) => Err(format!("{what} is not valid JSON: {err}")),
    }
}

fn to_bytes(map: Map<String, Value>) -> Vec<u8> {
    let mut text = serde_json::to_string_pretty(&Value::Object(map)).expect("a map serializes");
    text.push('\n');
    text.into_bytes()
}

/// `.claude.json` without the logged-in account, so Claude Code asks to log in.
pub fn log_out(claude_json: &[u8]) -> Result<Vec<u8>, String> {
    let mut map = parse_object(claude_json, ".claude.json")?;
    // `shift_remove` keeps the other keys in order; `remove` would not.
    map.shift_remove("oauthAccount");
    Ok(to_bytes(map))
}

/// `settings.json` with the DeepSeek `env` keys removed. An `env` object left
/// empty is removed too.
pub fn remove_deepseek_env(settings: &[u8]) -> Result<Vec<u8>, String> {
    let mut map = parse_object(settings, "settings.json")?;
    if let Some(Value::Object(env)) = map.get_mut("env") {
        for key in DEEPSEEK_ENV_KEYS {
            env.shift_remove(key);
        }
        if env.is_empty() {
            map.shift_remove("env");
        }
    }
    Ok(to_bytes(map))
}

/// `settings.json` (created if `None`) with the DeepSeek `env` keys set.
pub fn add_deepseek_env(
    settings: Option<&[u8]>,
    key: &str,
    model: &str,
) -> Result<Vec<u8>, String> {
    let mut map = match settings {
        Some(text) => parse_object(text, "settings.json")?,
        None => Map::new(),
    };
    let env = map.entry("env").or_insert_with(|| json!({}));
    let Value::Object(env) = env else {
        return Err("settings.json: env is not a JSON object".into());
    };
    for (name, value) in [
        ("ANTHROPIC_BASE_URL", DEEPSEEK_BASE_URL),
        ("ANTHROPIC_AUTH_TOKEN", key),
        ("ANTHROPIC_MODEL", model),
        ("ANTHROPIC_SMALL_FAST_MODEL", model),
        ("API_TIMEOUT_MS", "600000"),
        ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    ] {
        env.insert(name.into(), value.into());
    }
    Ok(to_bytes(map))
}

fn account_field(claude_json: &[u8], field: &str) -> Option<String> {
    let value: Value = serde_json::from_slice(claude_json).ok()?;
    value["oauthAccount"][field].as_str().map(String::from)
}

/// The account UUID of the logged-in account, if any.
pub fn account_uuid(claude_json: &[u8]) -> Option<String> {
    account_field(claude_json, "accountUuid")
}

/// The email address of the logged-in account, if any.
pub fn account_email(claude_json: &[u8]) -> Option<String> {
    account_field(claude_json, "emailAddress")
}

/// Whether `settings.json` points Claude Code at DeepSeek.
pub fn is_deepseek(settings: &[u8]) -> bool {
    serde_json::from_slice::<Value>(settings)
        .is_ok_and(|value| value["env"]["ANTHROPIC_BASE_URL"] == DEEPSEEK_BASE_URL)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(bytes: &[u8]) -> Vec<String> {
        let value: Value = serde_json::from_slice(bytes).unwrap();
        value.as_object().unwrap().keys().cloned().collect()
    }

    #[test]
    fn log_out_removes_only_the_account_and_keeps_key_order() {
        let input = br#"{"z":1,"oauthAccount":{"accountUuid":"u"},"userID":"x","a":{"b":2}}"#;
        let output = log_out(input).unwrap();
        assert_eq!(keys(&output), ["z", "userID", "a"]);
        assert_eq!(account_uuid(&output), None);
    }

    #[test]
    fn log_out_rejects_invalid_json() {
        assert!(log_out(b"{ nope").is_err());
        assert!(log_out(b"[1]").is_err());
    }

    #[test]
    fn deepseek_env_is_added_next_to_existing_settings() {
        let input = br#"{"model":"opus","env":{"MINE":"1"}}"#;
        let output = add_deepseek_env(Some(input), "sk-1", "deepseek-reasoner").unwrap();
        let value: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(value["model"], "opus");
        assert_eq!(value["env"]["MINE"], "1");
        assert_eq!(value["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-1");
        assert_eq!(value["env"]["ANTHROPIC_MODEL"], "deepseek-reasoner");
        assert_eq!(
            value["env"]["ANTHROPIC_SMALL_FAST_MODEL"],
            "deepseek-reasoner"
        );
        assert!(is_deepseek(&output));
    }

    #[test]
    fn deepseek_env_creates_settings_when_missing() {
        let output = add_deepseek_env(None, "sk-1", DEEPSEEK_DEFAULT_MODEL).unwrap();
        assert_eq!(keys(&output), ["env"]);
        assert!(is_deepseek(&output));
    }

    #[test]
    fn deepseek_env_rejects_a_non_object_env() {
        assert!(add_deepseek_env(Some(br#"{"env":3}"#), "k", "m").is_err());
    }

    #[test]
    fn removing_deepseek_env_keeps_other_env_keys() {
        let with = add_deepseek_env(Some(br#"{"env":{"MINE":"1"}}"#), "k", "m").unwrap();
        let without = remove_deepseek_env(&with).unwrap();
        let value: Value = serde_json::from_slice(&without).unwrap();
        assert_eq!(value["env"], json!({"MINE": "1"}));
        assert!(!is_deepseek(&without));
    }

    #[test]
    fn removing_deepseek_env_drops_an_empty_env() {
        let with = add_deepseek_env(Some(br#"{"model":"opus"}"#), "k", "m").unwrap();
        let without = remove_deepseek_env(&with).unwrap();
        assert_eq!(keys(&without), ["model"]);
    }

    #[test]
    fn reads_the_account() {
        let input = br#"{"oauthAccount":{"accountUuid":"u-1","emailAddress":"me@x.com"}}"#;
        assert_eq!(account_uuid(input).as_deref(), Some("u-1"));
        assert_eq!(account_email(input).as_deref(), Some("me@x.com"));
        assert_eq!(account_email(b"{}"), None);
        assert_eq!(account_email(b"nope"), None);
    }
}
