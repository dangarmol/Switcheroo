//! Self-hosted servers for `new --selfhosted <URL>`: llama.cpp's llama-server,
//! or any server with the Anthropic Messages API and an OpenAI-style model
//! list. Switcheroo asks the server which models it has (`GET /v1/models`)
//! and, from llama.cpp, the context size (`GET /props`), through `curl`.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::providers::MODEL_KEYS;

/// The token written when the server takes no API key: Claude Code needs one
/// to replace the claude.ai login.
pub const NO_KEY: &str = "no-key";

/// The server root Claude Code needs as `ANTHROPIC_BASE_URL` (it adds
/// `/v1/messages` itself), from what the user typed.
pub fn base_url(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"));
    let valid = rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
        && !url.chars().any(char::is_whitespace);
    if !valid {
        return Err(format!(
            "{url:?} is not a server URL like http://llm.lan:8080"
        ));
    }
    let url = url.trim_end_matches('/');
    Ok(url.strip_suffix("/v1").unwrap_or(url).to_string())
}

#[derive(Debug, PartialEq)]
pub struct Model {
    pub id: String,
    /// llama.cpp's router mode reports each model's state (`loaded`,
    /// `unloaded`, ...); a server with one model reports none.
    pub status: Option<String>,
}

/// The models in a `GET /v1/models` reply.
pub fn parse_models(reply: &[u8]) -> Result<Vec<Model>, String> {
    let value: Value =
        serde_json::from_slice(reply).map_err(|_| "the reply is not JSON".to_string())?;
    let Some(models) = value["data"].as_array() else {
        return Err("the reply holds no model list".into());
    };
    Ok(models
        .iter()
        .filter_map(|model| {
            Some(Model {
                id: model["id"].as_str()?.to_string(),
                status: model["status"]["value"].as_str().map(String::from),
            })
        })
        .collect())
}

/// The context size in llama.cpp's `GET /props` reply.
pub fn parse_context(reply: &[u8]) -> Option<u64> {
    let value: Value = serde_json::from_slice(reply).ok()?;
    value["default_generation_settings"]["n_ctx"].as_u64()
}

/// Where to ask for `model`'s context size, or `None` when asking would make
/// a router load the model.
pub fn props_url(base_url: &str, model: &Model) -> Option<String> {
    match model.status.as_deref() {
        None => Some(format!("{base_url}/props")),
        Some("loaded") => Some(format!(
            "{base_url}/props?model={}&autoload=false",
            percent_encode(&model.id)
        )),
        Some(_) => None,
    }
}

/// `text` for a URL query: everything but letters, digits and `-._~` as `%XX`.
fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// The `env` settings for a session on this server: the model fills every
/// model slot, and the server's context size, when known, tells Claude Code
/// when to compact.
pub fn env(
    base_url: &str,
    token: &str,
    model: &str,
    context: Option<u64>,
) -> Vec<(&'static str, String)> {
    let mut env = vec![
        ("ANTHROPIC_BASE_URL", base_url.to_string()),
        ("ANTHROPIC_AUTH_TOKEN", token.to_string()),
    ];
    env.extend(MODEL_KEYS.map(|key| (key, model.to_string())));
    if let Some(context) = context {
        env.push(("CLAUDE_CODE_AUTO_COMPACT_WINDOW", context.to_string()));
    }
    env
}

/// How `new` and `list` name a session on this server.
pub fn label(model: &str, base_url: &str) -> String {
    format!("Self-hosted: {model} at {base_url}")
}

/// GETs `url` with `curl`, sending `token` as a bearer token.
pub fn get(url: &str, token: &str) -> Result<Vec<u8>, String> {
    let mut child = Command::new("curl")
        .args(["--silent", "--show-error", "--fail", "--max-time", "10"])
        .args(["--config", "-", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("running curl: {err}"))?;
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(curl_config(token).as_bytes())
        .map_err(|err| format!("running curl: {err}"))?;
    let output = child
        .wait_with_output()
        .map_err(|err| format!("running curl: {err}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "GET {url}: {}",
            err.trim().trim_start_matches("curl: ")
        ));
    }
    Ok(output.stdout)
}

/// The `curl` config, read from stdin, that sends the token: this keeps it
/// off the command line.
fn curl_config(token: &str) -> String {
    let token = token.replace('\\', "\\\\").replace('"', "\\\"");
    format!("header = \"Authorization: Bearer {token}\"\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::managed_keys;

    #[test]
    fn base_url_is_the_server_root() {
        for typed in [
            "http://llm.lan:8080",
            "http://llm.lan:8080/",
            "http://llm.lan:8080/v1",
            "http://llm.lan:8080/v1/",
        ] {
            assert_eq!(base_url(typed).unwrap(), "http://llm.lan:8080", "{typed}");
        }
        assert_eq!(
            base_url("https://llm.example/proxy").unwrap(),
            "https://llm.example/proxy"
        );
    }

    #[test]
    fn base_url_needs_http_and_a_host() {
        for typed in ["llm.lan:8080", "ftp://llm.lan", "http://", "", "http:// x"] {
            assert!(base_url(typed).is_err(), "{typed:?}");
        }
    }

    #[test]
    fn parses_a_single_model_server() {
        // llama-server with one model: the id is the alias or the file path.
        let reply = br#"{"object":"list","data":[{"id":"qwen3-coder","object":"model",
            "owned_by":"llamacpp","meta":{"n_ctx_train":262144}}]}"#;
        assert_eq!(
            parse_models(reply).unwrap(),
            [Model {
                id: "qwen3-coder".into(),
                status: None
            }]
        );
    }

    #[test]
    fn parses_a_router_with_model_states() {
        let reply = br#"{"data":[
            {"id":"ggml-org/gpt-oss-20b-GGUF","status":{"value":"loaded","args":["-c","65536"]}},
            {"id":"unsloth/Qwen3-Coder:Q4_K_M","status":{"value":"unloaded"}}]}"#;
        assert_eq!(
            parse_models(reply).unwrap(),
            [
                Model {
                    id: "ggml-org/gpt-oss-20b-GGUF".into(),
                    status: Some("loaded".into())
                },
                Model {
                    id: "unsloth/Qwen3-Coder:Q4_K_M".into(),
                    status: Some("unloaded".into())
                },
            ]
        );
    }

    #[test]
    fn a_reply_without_a_model_list_is_an_error() {
        assert!(parse_models(b"<html>").is_err());
        assert!(parse_models(br#"{"error":"nope"}"#).is_err());
    }

    #[test]
    fn reads_the_context_size_from_props() {
        let reply =
            br#"{"default_generation_settings":{"n_ctx":65536,"params":{}},"total_slots":1}"#;
        assert_eq!(parse_context(reply), Some(65536));
        assert_eq!(
            parse_context(br#"{"default_generation_settings":{}}"#),
            None
        );
        assert_eq!(parse_context(b"nope"), None);
    }

    #[test]
    fn props_are_asked_without_loading_a_model() {
        let single = Model {
            id: "m".into(),
            status: None,
        };
        assert_eq!(
            props_url("http://h:8080", &single).as_deref(),
            Some("http://h:8080/props")
        );

        let loaded = Model {
            id: "org/model-GGUF:Q4_K_M".into(),
            status: Some("loaded".into()),
        };
        assert_eq!(
            props_url("http://h:8080", &loaded).as_deref(),
            Some("http://h:8080/props?model=org%2Fmodel-GGUF%3AQ4_K_M&autoload=false")
        );

        for status in ["unloaded", "loading", "sleeping"] {
            let model = Model {
                id: "m".into(),
                status: Some(status.into()),
            };
            assert_eq!(props_url("http://h:8080", &model), None, "{status}");
        }
    }

    #[test]
    fn env_puts_the_model_in_every_slot() {
        let env = env("http://h:8080", "sk-1", "qwen3-coder", Some(65536));
        assert_eq!(env[0], ("ANTHROPIC_BASE_URL", "http://h:8080".into()));
        assert_eq!(env[1], ("ANTHROPIC_AUTH_TOKEN", "sk-1".into()));
        for key in MODEL_KEYS {
            assert!(env.contains(&(key, "qwen3-coder".into())), "{key}");
        }
        assert!(env.contains(&("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "65536".into())));
    }

    #[test]
    fn env_leaves_the_context_to_claude_code_when_unknown() {
        let env = env("http://h:8080", NO_KEY, "m", None);
        assert!(
            !env.iter()
                .any(|(key, _)| *key == "CLAUDE_CODE_AUTO_COMPACT_WINDOW")
        );
    }

    #[test]
    fn env_keys_are_cleared_when_switching_away() {
        let managed = managed_keys();
        for (key, _) in env("http://h:8080", "k", "m", Some(1)) {
            assert!(managed.contains(&key), "{key}");
        }
    }

    #[test]
    fn curl_config_quotes_the_token() {
        assert_eq!(
            curl_config(r#"a"b\c"#),
            "header = \"Authorization: Bearer a\\\"b\\\\c\"\n"
        );
    }
}
