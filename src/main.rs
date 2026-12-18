mod cli;
mod commands;
mod curl;
mod edits;
mod fsutil;
mod keychain;
mod menu;
mod paths;
mod providers;
mod selfhosted;
mod store;
mod table;
mod usage;

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use clap_complete::CompleteEnv;

use cli::Cli;
use paths::Paths;

fn main() -> ExitCode {
    // With COMPLETE=<shell> set, prints the shell's completion script or the
    // completions it asks for, and exits.
    CompleteEnv::with_factory(Cli::command).complete();

    let cli = Cli::parse();
    let macos = cfg!(target_os = "macos");
    let result = Paths::from_env(|name| std::env::var(name).ok(), macos)
        .and_then(|paths| commands::run(cli.command, &paths));
    if let Err(err) = result {
        eprintln!("switcheroo: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
