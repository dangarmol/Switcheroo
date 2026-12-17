//! Providers for `new --byok`: where a pasted API key goes and which
//! settings come with it. Values follow each provider's own Claude Code guide
//! (checked December 2026), except where a comment says otherwise: the model
//! picker gets the provider's strongest model under Opus and Fable and its
//! cheapest under Haiku, even where the guide uses one model everywhere.
//! Model names change often, so `--model` overrides.

pub struct Provider {
    /// Name for `--byok=<id>`.
    pub id: &'static str,
    /// Name shown in the menu and in `list`.
    pub name: &'static str,
    /// `ANTHROPIC_BASE_URL`, or `None` for Anthropic itself.
    pub base_url: Option<&'static str>,
    /// The `env` key that holds the API key.
    pub key_var: &'static str,
    /// Other `env` settings.
    pub settings: &'static [(&'static str, &'static str)],
}

/// The settings that name a model; `--model` replaces those a provider sets,
/// or sets `ANTHROPIC_MODEL` if it sets none.
pub const MODEL_KEYS: [&str; 6] = [
    "ANTHROPIC_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

pub static PROVIDERS: &[Provider] = &[
    Provider {
        id: "anthropic",
        name: "Anthropic API key",
        base_url: None,
        key_var: "ANTHROPIC_API_KEY",
        settings: &[],
    },
    Provider {
        // api-docs.deepseek.com: Integrate with Claude Code, except Opus and
        // Fable: the guide maps them to flash too, which leaves the model
        // picker without DeepSeek's Pro model.
        id: "deepseek",
        name: "DeepSeek",
        base_url: Some("https://api.deepseek.com/anthropic"),
        key_var: "ANTHROPIC_AUTH_TOKEN",
        settings: &[
            ("ANTHROPIC_MODEL", "deepseek-flash[1m]"),
            ("ANTHROPIC_DEFAULT_OPUS_MODEL", "deepseek-v4-pro[1m]"),
            ("ANTHROPIC_DEFAULT_FABLE_MODEL", "deepseek-v4-pro[1m]"),
            ("ANTHROPIC_DEFAULT_SONNET_MODEL", "deepseek-flash[1m]"),
            ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "deepseek-flash"),
            ("CLAUDE_CODE_SUBAGENT_MODEL", "deepseek-flash"),
            ("CLAUDE_CODE_EFFORT_LEVEL", "max"),
            ("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "786432"),
        ],
    },
    Provider {
        // platform.kimi.ai: Use Kimi in Claude Code, except Opus and Fable:
        // kimi-k3.1-pro is the flagship since October 2026 and the guide does
        // not offer it yet.
        id: "kimi",
        name: "Kimi (Moonshot API)",
        base_url: Some("https://api.moonshot.ai/anthropic"),
        key_var: "ANTHROPIC_AUTH_TOKEN",
        settings: &[
            ("ANTHROPIC_MODEL", "kimi-k3[1m]"),
            ("ANTHROPIC_DEFAULT_OPUS_MODEL", "kimi-k3.1-pro[1m]"),
            ("ANTHROPIC_DEFAULT_SONNET_MODEL", "kimi-k3[1m]"),
            ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "kimi-k3[1m]"),
            ("ANTHROPIC_DEFAULT_FABLE_MODEL", "kimi-k3.1-pro[1m]"),
            ("CLAUDE_CODE_SUBAGENT_MODEL", "kimi-k3[1m]"),
        ],
    },
    Provider {
        // docs.z.ai: Claude Code. The guide leaves model mapping to Z.ai,
        // which shows Anthropic's names in the picker; the plan offers
        // GLM-5.4, GLM-5.3 and GLM-5.3-Flash (docs.z.ai/devpack/faq).
        id: "glm",
        name: "GLM (Z.ai Coding Plan)",
        base_url: Some("https://api.z.ai/api/anthropic"),
        key_var: "ANTHROPIC_AUTH_TOKEN",
        settings: &[
            ("ANTHROPIC_DEFAULT_OPUS_MODEL", "glm-5.4"),
            ("ANTHROPIC_DEFAULT_SONNET_MODEL", "glm-5.3"),
            ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "glm-5.3-flash"),
            ("ANTHROPIC_DEFAULT_FABLE_MODEL", "glm-5.4"),
            ("API_TIMEOUT_MS", "3000000"),
        ],
    },
    Provider {
        // alibabacloud.com: Model Studio, Claude Code (Coding Plan)
        id: "qwen",
        name: "Qwen (Alibaba Coding Plan)",
        base_url: Some("https://coding-intl.dashscope.aliyuncs.com/apps/anthropic"),
        key_var: "ANTHROPIC_AUTH_TOKEN",
        settings: &[
            ("ANTHROPIC_MODEL", "qwen3.7-plus"),
            ("ANTHROPIC_DEFAULT_OPUS_MODEL", "qwen3.7-plus"),
            ("ANTHROPIC_DEFAULT_SONNET_MODEL", "qwen3.7-plus"),
            ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "qwen3.7-plus"),
            ("ANTHROPIC_DEFAULT_FABLE_MODEL", "qwen3.7-plus"),
            ("CLAUDE_CODE_SUBAGENT_MODEL", "qwen3.7-plus"),
        ],
    },
    Provider {
        // alibabacloud.com: Model Studio, Claude Code (Token Plan)
        id: "qwen-token",
        name: "Qwen (Alibaba Token Plan)",
        base_url: Some("https://token-plan.ap-southeast-1.maas.aliyuncs.com/apps/anthropic"),
        key_var: "ANTHROPIC_AUTH_TOKEN",
        settings: &[
            ("ANTHROPIC_MODEL", "auto"),
            ("ANTHROPIC_DEFAULT_OPUS_MODEL", "qwen4-max"),
            ("ANTHROPIC_DEFAULT_SONNET_MODEL", "qwen3.8-flash"),
            ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "qwen3.6-flash"),
            ("ANTHROPIC_DEFAULT_FABLE_MODEL", "qwen4-max"),
            ("CLAUDE_CODE_SUBAGENT_MODEL", "auto"),
            ("CLAUDE_CODE_MAX_CONTEXT_TOKENS", "983616"),
        ],
    },
    Provider {
        // platform.minimax.io: M Plan, Claude Code, except Haiku: every M Plan
        // tier also includes MiniMax-M3.1-Flash (docs/m-plan/intro), which the
        // guide does not offer.
        id: "minimax",
        name: "MiniMax (M Plan)",
        base_url: Some("https://api.minimax.io/anthropic"),
        key_var: "ANTHROPIC_AUTH_TOKEN",
        settings: &[
            ("ANTHROPIC_MODEL", "MiniMax-M4[1m]"),
            ("ANTHROPIC_DEFAULT_OPUS_MODEL", "MiniMax-M4[1m]"),
            ("ANTHROPIC_DEFAULT_SONNET_MODEL", "MiniMax-M4[1m]"),
            ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "MiniMax-M3.1-Flash"),
            ("ANTHROPIC_DEFAULT_FABLE_MODEL", "MiniMax-M4[1m]"),
            ("CLAUDE_CODE_EFFORT_LEVEL", "max"),
            ("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "524288"),
        ],
    },
];

impl std::fmt::Debug for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Provider({})", self.id)
    }
}

impl PartialEq for Provider {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

pub fn find(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|provider| provider.id == id)
}

/// Every `env` key any provider sets: what a session must lose when it
/// switches to another provider or back to a login.
pub fn managed_keys() -> Vec<&'static str> {
    let mut keys = vec!["ANTHROPIC_BASE_URL"];
    for provider in PROVIDERS {
        keys.push(provider.key_var);
        keys.extend(provider.settings.iter().map(|(key, _)| *key));
    }
    keys.extend(MODEL_KEYS);
    keys.sort_unstable();
    keys.dedup();
    keys
}

impl Provider {
    /// The `env` entries for this provider with `key`, `model` replacing its
    /// model settings.
    pub fn env(&self, key: &str, model: Option<&str>) -> Vec<(&'static str, String)> {
        let mut env = Vec::new();
        if let Some(url) = self.base_url {
            env.push(("ANTHROPIC_BASE_URL", url.to_string()));
        }
        env.push((self.key_var, key.to_string()));
        for (name, value) in self.settings {
            let value = match model {
                Some(model) if MODEL_KEYS.contains(name) => model,
                _ => value,
            };
            env.push((name, value.to_string()));
        }
        let sets_a_model = self
            .settings
            .iter()
            .any(|(name, _)| MODEL_KEYS.contains(name));
        if let (Some(model), false) = (model, sets_a_model) {
            env.push(("ANTHROPIC_MODEL", model.to_string()));
        }
        env
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_found() {
        for provider in PROVIDERS {
            assert!(
                std::ptr::eq(find(provider.id).unwrap(), provider),
                "{}",
                provider.id
            );
        }
        assert!(find("nope").is_none());
    }

    #[test]
    fn every_provider_but_anthropic_has_an_https_base_url() {
        for provider in PROVIDERS {
            match provider.base_url {
                Some(url) => assert!(url.starts_with("https://"), "{}", provider.id),
                None => assert_eq!(provider.id, "anthropic"),
            }
        }
    }

    #[test]
    fn settings_never_set_the_url_or_a_key_themselves() {
        for provider in PROVIDERS {
            for (name, _) in provider.settings {
                assert!(
                    !matches!(
                        *name,
                        "ANTHROPIC_BASE_URL" | "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_API_KEY"
                    ),
                    "{}: {name}",
                    provider.id
                );
            }
        }
    }

    #[test]
    fn env_holds_url_key_and_settings() {
        let env = find("deepseek").unwrap().env("sk-1", None);
        assert_eq!(
            env[0],
            (
                "ANTHROPIC_BASE_URL",
                "https://api.deepseek.com/anthropic".into()
            )
        );
        assert_eq!(env[1], ("ANTHROPIC_AUTH_TOKEN", "sk-1".into()));
        assert!(env.contains(&("ANTHROPIC_DEFAULT_HAIKU_MODEL", "deepseek-flash".into())));
    }

    fn setting(id: &str, name: &str) -> Option<&'static str> {
        find(id)
            .unwrap()
            .settings
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| *value)
    }

    /// What Claude Code's model picker offers: the provider's strongest model
    /// under Opus, its cheapest under Haiku.
    #[test]
    fn the_model_picker_offers_each_providers_tiers() {
        // (provider, Opus, Sonnet, Haiku)
        let expected = [
            (
                "deepseek",
                "deepseek-v4-pro[1m]",
                "deepseek-flash[1m]",
                "deepseek-flash",
            ),
            ("kimi", "kimi-k3.1-pro[1m]", "kimi-k3[1m]", "kimi-k3[1m]"),
            ("glm", "glm-5.4", "glm-5.3", "glm-5.3-flash"),
            ("qwen", "qwen3.7-plus", "qwen3.7-plus", "qwen3.7-plus"),
            ("qwen-token", "qwen4-max", "qwen3.8-flash", "qwen3.6-flash"),
            (
                "minimax",
                "MiniMax-M4[1m]",
                "MiniMax-M4[1m]",
                "MiniMax-M3.1-Flash",
            ),
        ];
        for (id, opus, sonnet, haiku) in expected {
            assert_eq!(
                setting(id, "ANTHROPIC_DEFAULT_OPUS_MODEL"),
                Some(opus),
                "{id}"
            );
            assert_eq!(
                setting(id, "ANTHROPIC_DEFAULT_SONNET_MODEL"),
                Some(sonnet),
                "{id}"
            );
            assert_eq!(
                setting(id, "ANTHROPIC_DEFAULT_HAIKU_MODEL"),
                Some(haiku),
                "{id}"
            );
        }
    }

    /// Otherwise the picker lists Anthropic's Fable, which the provider
    /// cannot serve.
    #[test]
    fn fable_is_the_same_model_as_opus() {
        for provider in PROVIDERS {
            let opus = setting(provider.id, "ANTHROPIC_DEFAULT_OPUS_MODEL");
            let fable = setting(provider.id, "ANTHROPIC_DEFAULT_FABLE_MODEL");
            assert_eq!(fable, opus, "{}", provider.id);
        }
    }

    #[test]
    fn anthropic_uses_the_api_key_variable_and_no_url() {
        let env = find("anthropic").unwrap().env("sk-ant", None);
        assert_eq!(env, [("ANTHROPIC_API_KEY", "sk-ant".to_string())]);
    }

    #[test]
    fn model_replaces_every_model_setting() {
        let env = find("deepseek").unwrap().env("k", Some("deepseek-v4-pro"));
        for (name, value) in &env {
            if MODEL_KEYS.contains(name) {
                assert_eq!(value, "deepseek-v4-pro", "{name}");
            }
        }
        assert!(env.contains(&("CLAUDE_CODE_EFFORT_LEVEL", "max".into())));
    }

    #[test]
    fn model_is_added_for_providers_without_model_settings() {
        let env = find("anthropic")
            .unwrap()
            .env("k", Some("claude-fable-5-2"));
        assert!(env.contains(&("ANTHROPIC_MODEL", "claude-fable-5-2".into())));
        assert!(
            !find("anthropic")
                .unwrap()
                .env("k", None)
                .iter()
                .any(|(n, _)| *n == "ANTHROPIC_MODEL")
        );
    }

    #[test]
    fn managed_keys_cover_every_key_any_provider_writes() {
        let managed = managed_keys();
        for provider in PROVIDERS {
            for (name, _) in provider.env("k", Some("m")) {
                assert!(managed.contains(&name), "{}: {name}", provider.id);
            }
        }
    }
}
