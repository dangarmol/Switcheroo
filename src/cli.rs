//! Command-line parsing with clap, which also drives shell completion.

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{ArgGroup, Parser, Subcommand};
use clap_complete::engine::{ArgValueCandidates, CompletionCandidate};

use crate::paths::Paths;
use crate::providers::{self, PROVIDERS, Provider};
use crate::selfhosted;
use crate::store::Store;

#[derive(Debug, Parser)]
#[command(
    name = "switcheroo",
    version,
    about = "Switch Claude Code between saved sessions",
    arg_required_else_help = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, PartialEq, Subcommand)]
pub enum Command {
    /// Name the live Claude Code session (run once, first)
    Setup {
        /// Name for the live session
        name: String,
    },
    /// Save the live session and start an empty one
    #[command(group = ArgGroup::new("backend").args(["byok", "selfhosted"]))]
    New {
        /// Name for the new session
        name: String,
        /// Use an API key read from stdin; without a provider, a menu lists them
        #[arg(
            long,
            value_name = "provider",
            num_args = 0..=1,
            require_equals = true,
            value_parser = provider_parser(),
        )]
        byok: Option<Option<&'static Provider>>,
        /// Use a self-hosted server (llama.cpp's llama-server or any
        /// Anthropic-compatible one); a menu lists its models
        #[arg(long, value_name = "URL", value_parser = selfhosted::base_url)]
        selfhosted: Option<String>,
        /// With --byok: use this model instead of the provider's defaults.
        /// With --selfhosted: use this model of the server's
        #[arg(long, value_name = "M", requires = "backend")]
        model: Option<String>,
        /// Save the live session even if another account is logged in
        #[arg(long)]
        force: bool,
    },
    /// Save the live session and switch to <name>
    Load {
        /// The session to switch to
        #[arg(add = session_names())]
        name: String,
        /// Save the live session even if another account is logged in
        #[arg(long)]
        force: bool,
    },
    /// List sessions, the live one marked with *
    List {
        /// Also show each claude.ai login's session (5-hour) and weekly limits,
        /// asking Anthropic; renews saved logins that have expired
        #[arg(long)]
        usage: bool,
    },
    /// Print the live session
    Current,
    /// Delete a session that is not live
    Remove {
        /// The session to delete
        #[arg(add = session_names())]
        name: String,
    },
}

/// Accepts the provider ids (and offers them to the shell's completion).
fn provider_parser() -> impl TypedValueParser<Value = &'static Provider> {
    PossibleValuesParser::new(PROVIDERS.iter().map(|provider| provider.id))
        .map(|id| providers::find(&id).expect("only known ids pass"))
}

/// Completes the saved session names; nothing when they cannot be read.
fn session_names() -> ArgValueCandidates {
    ArgValueCandidates::new(|| {
        let macos = cfg!(target_os = "macos");
        let names = Paths::from_env(|name| std::env::var(name).ok(), macos)
            .and_then(|paths| Store::new(paths.store).list())
            .unwrap_or_default();
        names.into_iter().map(CompletionCandidate::new).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use clap::error::ErrorKind;

    fn parse_str(line: &str) -> Result<Command, clap::Error> {
        let args = std::iter::once("switcheroo").chain(line.split_whitespace());
        Cli::try_parse_from(args).map(|cli| cli.command)
    }

    #[test]
    fn definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_every_command() {
        assert_eq!(
            parse_str("setup a").unwrap(),
            Command::Setup { name: "a".into() }
        );
        assert_eq!(
            parse_str("new a").unwrap(),
            Command::New {
                name: "a".into(),
                byok: None,
                selfhosted: None,
                model: None,
                force: false
            }
        );
        assert_eq!(
            parse_str("load a --force").unwrap(),
            Command::Load {
                name: "a".into(),
                force: true
            }
        );
        assert_eq!(parse_str("list").unwrap(), Command::List { usage: false });
        assert_eq!(
            parse_str("list --usage").unwrap(),
            Command::List { usage: true }
        );
        assert_eq!(parse_str("current").unwrap(), Command::Current);
        assert_eq!(
            parse_str("remove a").unwrap(),
            Command::Remove { name: "a".into() }
        );
    }

    #[test]
    fn byok_alone_asks_with_a_menu() {
        assert_eq!(
            parse_str("new ds --byok").unwrap(),
            Command::New {
                name: "ds".into(),
                byok: Some(None),
                selfhosted: None,
                model: None,
                force: false
            }
        );
    }

    #[test]
    fn byok_with_a_provider_and_flags_in_any_order() {
        assert_eq!(
            parse_str("new --model m ds --force --byok=deepseek").unwrap(),
            Command::New {
                name: "ds".into(),
                byok: Some(Some(providers::find("deepseek").unwrap())),
                selfhosted: None,
                model: Some("m".into()),
                force: true
            }
        );
    }

    #[test]
    fn selfhosted_takes_the_server_url_as_its_root() {
        assert_eq!(
            parse_str("new local --selfhosted http://llm.lan:8080/v1/ --model m").unwrap(),
            Command::New {
                name: "local".into(),
                byok: None,
                selfhosted: Some("http://llm.lan:8080".into()),
                model: Some("m".into()),
                force: false
            }
        );
    }

    #[test]
    fn unknown_providers_are_listed_in_the_error() {
        let err = parse_str("new ds --byok=nope").unwrap_err().to_string();
        assert!(
            err.contains("deepseek") && err.contains("anthropic"),
            "{err}"
        );
    }

    #[test]
    fn help_and_version_win_over_everything() {
        assert_eq!(
            parse_str("load --help").unwrap_err().kind(),
            ErrorKind::DisplayHelp
        );
        assert_eq!(
            parse_str("-V").unwrap_err().kind(),
            ErrorKind::DisplayVersion
        );
    }

    #[test]
    fn rejects_bad_usage() {
        for line in [
            "",
            "frobnicate",
            "setup",
            "setup a b",
            "list x",
            "new a --model",
            "new a --model m",
            "new a --byok=",
            "new a --deepseek",
            "load a --byok",
            "setup a --force",
            "remove a --force",
            "list --bogus",
            "new a --selfhosted",
            "new a --selfhosted ftp://llm.lan",
            "new a --byok --selfhosted http://llm.lan",
            "new a --byok=deepseek --selfhosted http://llm.lan",
            "load a --selfhosted http://llm.lan",
        ] {
            assert!(parse_str(line).is_err(), "{line:?} should fail");
        }
    }
}
