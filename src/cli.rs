//! Command-line parsing. Hand-written: there are only a few commands and flags.

pub const USAGE: &str = "\
Usage: switcheroo <command>

Commands:
  setup <name>                     Name the live Claude Code session (run once, first)
  new <name> [--force]             Save the live session and start an empty one
  new <name> --deepseek [--model M] [--force]
                                   Same, using a DeepSeek API key read from stdin
  load <name> [--force]            Save the live session and switch to <name>
  list                             List sessions, the live one marked with *
  current                          Print the live session
  remove <name>                    Delete a session that is not live

Options:
  --force      Save the live session even if another account is logged in
  -h, --help   Show this help
  -V, --version
";

#[derive(Debug, PartialEq)]
pub enum Command {
    Setup {
        name: String,
    },
    New {
        name: String,
        deepseek: bool,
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

/// Parses the arguments after the program name.
pub fn parse(args: &[String]) -> Result<Command, String> {
    let mut positional = Vec::new();
    let mut force = false;
    let mut deepseek = false;
    let mut model = None;

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--force" => force = true,
            "--deepseek" => deepseek = true,
            "--model" => match iter.next() {
                Some(value) => model = Some(value.clone()),
                None => return Err("--model needs a value".into()),
            },
            flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ => positional.push(arg.as_str()),
        }
    }

    let Some((&command, rest)) = positional.split_first() else {
        return Err("missing command".into());
    };
    let flags_allowed = match command {
        "new" => true,
        "load" => !deepseek && model.is_none(),
        _ => !force && !deepseek && model.is_none(),
    };
    if !flags_allowed {
        return Err(format!("option not supported by {command}"));
    }
    if model.is_some() && !deepseek {
        return Err("--model needs --deepseek".into());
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
            deepseek,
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
                deepseek: false,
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
    fn parses_deepseek_flags_in_any_order() {
        assert_eq!(
            parse_str("new --model m ds --force --deepseek"),
            Ok(Command::New {
                name: "ds".into(),
                deepseek: true,
                model: Some("m".into()),
                force: true
            })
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
            "load a --deepseek",
            "setup a --force",
            "remove a --force",
            "list --bogus",
        ] {
            assert!(parse_str(line).is_err(), "{line:?} should fail");
        }
    }
}
