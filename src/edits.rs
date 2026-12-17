//! The few edits inside Claude Code's files: logging out locally, a
//! provider's `env` keys, and reading the account for display and the safety
//! check.

use serde_json::{Map, Value, json};

use crate::providers::{self, PROVIDERS, Provider};
use crate::selfhosted;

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

/// Removes every provider key from `env`.
fn clear_provider_keys(env: &mut Map<String, Value>) {
    for key in providers::managed_keys() {
        env.shift_remove(key);
    }
}

/// `settings.json` without any provider's `env` keys. An `env` object left
/// empty is removed too.
pub fn remove_provider_env(settings: &[u8]) -> Result<Vec<u8>, String> {
    let mut map = parse_object(settings, "settings.json")?;
    if let Some(Value::Object(env)) = map.get_mut("env") {
        clear_provider_keys(env);
        if env.is_empty() {
            map.shift_remove("env");
        }
    }
    Ok(to_bytes(map))
}

/// `settings.json` (created if `None`) with the `env` entries of a provider
/// or self-hosted server; keys of any previous provider are removed first.
pub fn add_provider_env(
    settings: Option<&[u8]>,
    entries: &[(&str, String)],
) -> Result<Vec<u8>, String> {
    let mut map = match settings {
        Some(text) => parse_object(text, "settings.json")?,
        None => Map::new(),
    };
    let env = map.entry("env").or_insert_with(|| json!({}));
    let Value::Object(env) = env else {
        return Err("settings.json: env is not a JSON object".into());
    };
    clear_provider_keys(env);
    for (name, value) in entries {
        env.insert((*name).into(), value.as_str().into());
    }
    Ok(to_bytes(map))
}

/// The provider `settings.json` points Claude Code at, if any.
pub fn provider_of(settings: &[u8]) -> Option<&'static Provider> {
    let value: Value = serde_json::from_slice(settings).ok()?;
    let env = &value["env"];
    match env["ANTHROPIC_BASE_URL"].as_str() {
        Some(url) => PROVIDERS.iter().find(|p| p.base_url == Some(url)),
        None if env["ANTHROPIC_API_KEY"].is_string() => providers::find("anthropic"),
        None => None,
    }
}

/// How `list` describes a session on a self-hosted server: one whose base URL
/// belongs to no known provider.
pub fn selfhosted_of(settings: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(settings).ok()?;
    let env = &value["env"];
    let url = env["ANTHROPIC_BASE_URL"].as_str()?;
    if PROVIDERS
        .iter()
        .any(|provider| provider.base_url == Some(url))
    {
        return None;
    }
    let model = env["ANTHROPIC_MODEL"].as_str().unwrap_or("default model");
    Some(selfhosted::label(model, url))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(bytes: &[u8]) -> Vec<String> {
        let value: Value = serde_json::from_slice(bytes).unwrap();
        value.as_object().unwrap().keys().cloned().collect()
    }

    fn env(bytes: &[u8]) -> Value {
        serde_json::from_slice::<Value>(bytes).unwrap()["env"].clone()
    }

    fn provider(id: &str) -> &'static Provider {
        providers::find(id).unwrap()
    }

    fn add(
        settings: Option<&[u8]>,
        id: &str,
        key: &str,
        model: Option<&str>,
    ) -> Result<Vec<u8>, String> {
        add_provider_env(settings, &provider(id).env(key, model))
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
    fn provider_env_is_added_next_to_existing_settings() {
        let input = br#"{"model":"opus","env":{"MINE":"1"}}"#;
        let output = add(Some(input), "deepseek", "sk-1", None).unwrap();
        let value: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(value["model"], "opus");
        assert_eq!(value["env"]["MINE"], "1");
        assert_eq!(value["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-1");
        assert_eq!(value["env"]["ANTHROPIC_MODEL"], "deepseek-flash[1m]");
        assert_eq!(provider_of(&output), Some(provider("deepseek")));
    }

    #[test]
    fn provider_env_creates_settings_when_missing() {
        let output = add(None, "glm", "k", None).unwrap();
        assert_eq!(keys(&output), ["env"]);
        assert_eq!(provider_of(&output), Some(provider("glm")));
    }

    #[test]
    fn provider_env_rejects_a_non_object_env() {
        assert!(add(Some(br#"{"env":3}"#), "glm", "k", None).is_err());
    }

    #[test]
    fn a_new_provider_replaces_every_key_of_the_previous_one() {
        let deepseek = add(None, "deepseek", "k1", None).unwrap();
        let glm = add(Some(&deepseek), "glm", "k2", None).unwrap();
        let env = env(&glm);
        assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], "k2");
        assert!(env.get("ANTHROPIC_MODEL").is_none(), "{env}");
        assert!(env.get("CLAUDE_CODE_EFFORT_LEVEL").is_none(), "{env}");

        let anthropic = add(Some(&glm), "anthropic", "k3", None).unwrap();
        assert_eq!(env_keys(&anthropic), ["ANTHROPIC_API_KEY"]);
        assert_eq!(provider_of(&anthropic), Some(provider("anthropic")));
    }

    fn env_keys(bytes: &[u8]) -> Vec<String> {
        env(bytes).as_object().unwrap().keys().cloned().collect()
    }

    #[test]
    fn removing_provider_env_keeps_other_env_keys() {
        let input = br#"{"env":{"MINE":"1"}}"#;
        let with = add(Some(input), "kimi", "k", Some("m")).unwrap();
        let without = remove_provider_env(&with).unwrap();
        assert_eq!(env(&without), json!({"MINE": "1"}));
        assert_eq!(provider_of(&without), None);
    }

    #[test]
    fn removing_provider_env_drops_an_empty_env() {
        let input = br#"{"model":"opus"}"#;
        let with = add(Some(input), "minimax", "k", None).unwrap();
        let without = remove_provider_env(&with).unwrap();
        assert_eq!(keys(&without), ["model"]);
    }

    #[test]
    fn unknown_base_urls_are_no_known_provider() {
        let input = br#"{"env":{"ANTHROPIC_BASE_URL":"https://proxy.example"}}"#;
        assert_eq!(provider_of(input), None);
        assert_eq!(provider_of(b"nope"), None);
    }

    #[test]
    fn describes_a_selfhosted_session() {
        let input = br#"{"env":{"ANTHROPIC_BASE_URL":"http://h:8080","ANTHROPIC_MODEL":"qwen"}}"#;
        assert_eq!(
            selfhosted_of(input).as_deref(),
            Some("Self-hosted: qwen at http://h:8080")
        );

        let deepseek = add(None, "deepseek", "k", None).unwrap();
        assert_eq!(selfhosted_of(&deepseek), None);
        let anthropic = add(None, "anthropic", "k", None).unwrap();
        assert_eq!(selfhosted_of(&anthropic), None);
        assert_eq!(selfhosted_of(br#"{"model":"opus"}"#), None);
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
