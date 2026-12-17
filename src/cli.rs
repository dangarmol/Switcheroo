//! Command-line parsing. Hand-written: there are only a few commands and flags.

use crate::providers::{self, PROVIDERS};

pub const USAGE: &str = "\
Usage: switcheroo <command>

Commands:
  setup <name>                     Name the live Claude Code session (run once, first)
  new <name> [--force]             Save the live session and start an empty one
  new <name> --byok[=<provider>] [--model M] [--force]
                                   Same, using an API key read from stdin; without
                                   a provider, a menu lists them
  load <name> [--force]            Save the live session and switch to <name>
  list                             List sessions, the live one marked with *
  current                          Print the live session
  remove <name>                    Delete a session that is not live

Options:
  --force      Save the live session even if another account is logged in
  --model M    With --byok: use model M instead of the provider's defaults
  -h, --help   Show this help
  -V, --version
";

/// How `new --byok` picks its provider.
#[derive(Debug, PartialEq)]
pub enum Byok {
    /// `--byok`: ask with a menu.
    Menu,
    /// `--byok=<id>`.
    Provider(&'static providers::Provider),
}

#[derive(Debug, PartialEq)]
pub enum Command {
    Setup {
        name: String,
    },
    New {
        name: String,
        byok: Option<Byok>,
        model: Option<String>,
        force: bool,
    },
    Load {
        name: String,
        force: bool,
    },
    List,
    Current,
    Remove {
        name: String,
    },
    Help,
    Version,
}

fn provider_ids() -> String {
    PROVIDERS
        .iter()
        .map(|provider| provider.id)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parses the arguments after the program name.
pub fn parse(args: &[String]) -> Result<Command, String> {
    let mut positional = Vec::new();
    let mut force = false;
    let mut byok = None;
    let mut model = None;

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--force" => force = true,
            "--byok" => byok = Some(Byok::Menu),
            "--model" => match iter.next() {
                Some(value) => model = Some(value.clone()),
                None => return Err("--model needs a value".into()),
            },
            flag if flag.starts_with("--byok=") => {
                let id = &flag["--byok=".len()..];
                let provider = providers::find(id)
                    .ok_or_else(|| format!("unknown provider {id:?}; known: {}", provider_ids()))?;
                byok = Some(Byok::Provider(provider));
            }
            flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ => positional.push(arg.as_str()),
        }
    }

    let Some((&command, rest)) = positional.split_first() else {
        return Err("missing command".into());
    };
    let flags_allowed = match command {
        "new" => true,
        "load" => byok.is_none() && model.is_none(),
        _ => !force && byok.is_none() && model.is_none(),
    };
    if !flags_allowed {
        return Err(format!("option not supported by {command}"));
    }
    if model.is_some() && byok.is_none() {
        return Err("--model needs --byok".into());
    }

    let name = || match rest {
        [name] => Ok(name.to_string()),
        _ => Err(format!("{command} needs exactly one session name")),
    };
    let nothing = |cmd: Command| match rest {
        [] => Ok(cmd),
        _ => Err(format!("{command} takes no arguments")),
    };
    match command {
        "setup" => Ok(Command::Setup { name: name()? }),
        "new" => Ok(Command::New {
            name: name()?,
            byok,
            model,
            force,
        }),
        "load" => Ok(Command::Load {
            name: name()?,
            force,
        }),
        "list" => nothing(Command::List),
        "current" => nothing(Command::Current),
        "remove" => Ok(Command::Remove { name: name()? }),
        other => Err(format!("unknown command {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(line: &str) -> Result<Command, String> {
        let args: Vec<String> = line.split_whitespace().map(String::from).collect();
        parse(&args)
    }

    #[test]
    fn parses_every_command() {
        assert_eq!(
            parse_str("setup a"),
            Ok(Command::Setup { name: "a".into() })
        );
        assert_eq!(
            parse_str("new a"),
            Ok(Command::New {
                name: "a".into(),
                byok: None,
                model: None,
                force: false
            })
        );
        assert_eq!(
            parse_str("load a --force"),
            Ok(Command::Load {
                name: "a".into(),
                force: true
            })
        );
        assert_eq!(parse_str("list"), Ok(Command::List));
        assert_eq!(parse_str("current"), Ok(Command::Current));
        assert_eq!(
            parse_str("remove a"),
            Ok(Command::Remove { name: "a".into() })
        );
    }

    #[test]
    fn byok_alone_asks_with_a_menu() {
        assert_eq!(
            parse_str("new ds --byok"),
            Ok(Command::New {
                name: "ds".into(),
                byok: Some(Byok::Menu),
                model: None,
                force: false
            })
        );
    }

    #[test]
    fn byok_with_a_provider_and_flags_in_any_order() {
        assert_eq!(
            parse_str("new --model m ds --force --byok=deepseek"),
            Ok(Command::New {
                name: "ds".into(),
                byok: Some(Byok::Provider(providers::find("deepseek").unwrap())),
                model: Some("m".into()),
                force: true
            })
        );
    }

    #[test]
    fn unknown_providers_are_listed_in_the_error() {
        let err = parse_str("new ds --byok=nope").unwrap_err();
        assert!(
            err.contains("deepseek") && err.contains("anthropic"),
            "{err}"
        );
    }

    #[test]
    fn help_and_version_win_over_everything() {
        assert_eq!(parse_str("load --help"), Ok(Command::Help));
        assert_eq!(parse_str("-V"), Ok(Command::Version));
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
        ] {
            assert!(parse_str(line).is_err(), "{line:?} should fail");
        }
    }
}
