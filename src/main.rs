mod cli;
mod commands;
mod edits;
mod fsutil;
mod keychain;
mod menu;
mod paths;
mod providers;
mod store;

use std::process::ExitCode;

use cli::Command;
use paths::Paths;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match cli::parse(&args) {
        Ok(command) => command,
        Err(err) => {
            eprintln!("switcheroo: {err}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    match command {
        Command::Help => print!("{}", cli::USAGE),
        Command::Version => println!("switcheroo {}", env!("CARGO_PKG_VERSION")),
        command => {
            let macos = cfg!(target_os = "macos");
            let result = Paths::from_env(|name| std::env::var(name).ok(), macos)
                .and_then(|paths| commands::run(command, &paths));
            if let Err(err) = result {
                eprintln!("switcheroo: {err}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
