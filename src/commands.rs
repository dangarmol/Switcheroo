//! What each command does.

use std::io::{BufRead, IsTerminal};
use std::process::Command as Process;

use crate::cli::{Byok, Command};
use crate::edits;
use crate::fsutil::{read_optional, remove_optional, write_private};
use crate::menu;
use crate::paths::Paths;
use crate::providers::{PROVIDERS, Provider};
use crate::store::{Store, validate_name};

const RELOAD: &str = "Reload the VSCodium/Coder window (\"Developer: Reload Window\") \
                      and restart any running `claude` sessions.";

pub fn run(command: Command, paths: &Paths) -> Result<(), String> {
    let store = Store::new(paths.store.clone());
    match command {
        Command::Setup { name } => setup(&store, paths, &name),
        Command::New {
            name,
            byok,
            model,
            force,
        } => new(&store, paths, &name, byok, model.as_deref(), force),
        Command::Load { name, force } => load(&store, paths, &name, force),
        Command::List => list(&store, paths),
        Command::Current => {
            println!("{}", store.active()?);
            Ok(())
        }
        Command::Remove { name } => remove(&store, &name),
        Command::Help | Command::Version => unreachable!("handled in main"),
    }
}

fn setup(store: &Store, paths: &Paths, name: &str) -> Result<(), String> {
    validate_name(name)?;
    if store.is_set_up() {
        return Err(format!(
            "already set up; the live session is '{}'",
            store.active()?
        ));
    }
    store.save_live(name, paths)?;
    store.set_active(name)?;
    println!("Saved the live session as '{name}'.");
    Ok(())
}

fn new(
    store: &Store,
    paths: &Paths,
    name: &str,
    byok: Option<Byok>,
    model: Option<&str>,
    force: bool,
) -> Result<(), String> {
    validate_name(name)?;
    let active = store.active()?;
    if store.exists(name) {
        return Err(format!("session '{name}' already exists"));
    }
    check_account(store, paths, &active, force)?;

    // Work out every change, including asking for the key, before touching
    // anything.
    let provider = match byok {
        None => None,
        Some(Byok::Provider(provider)) => Some(provider),
        Some(Byok::Menu) => Some(choose_provider()?),
    };
    let claude_json = read_optional(paths.claude_json())?
        .map(|bytes| edits::log_out(&bytes))
        .transpose()?;
    let settings = read_optional(paths.settings())?;
    let settings = match provider {
        Some(provider) => {
            let key = read_api_key(provider.name)?;
            Some(edits::add_provider_env(
                settings.as_deref(),
                provider,
                &key,
                model,
            )?)
        }
        None => settings
            .map(|bytes| edits::remove_provider_env(&bytes))
            .transpose()?,
    };

    store.save_live(&active, paths)?;
    store.create(name)?;
    remove_optional(paths.credentials())?;
    if let Some(bytes) = claude_json {
        write_private(paths.claude_json(), &bytes)?;
    }
    if let Some(bytes) = settings {
        write_private(paths.settings(), &bytes)?;
    }
    store.set_active(name)?;

    if let Some(provider) = provider {
        println!(
            "Saved '{active}' and started session '{name}' with {}.",
            provider.name
        );
    } else {
        println!(
            "Saved '{active}' and started session '{name}'. \
             Log in from the extension or with `claude /login`."
        );
    }
    println!("{RELOAD}");
    Ok(())
}

fn load(store: &Store, paths: &Paths, name: &str, force: bool) -> Result<(), String> {
    validate_name(name)?;
    let active = store.active()?;
    if name == active {
        println!("'{name}' is already live.");
        return Ok(());
    }
    if !store.exists(name) {
        return Err(format!("no session named '{name}'"));
    }
    check_account(store, paths, &active, force)?;

    store.save_live(&active, paths)?;
    store.restore(name, paths)?;
    store.set_active(name)?;
    println!("Saved '{active}' and loaded '{name}'.");
    println!("{RELOAD}");
    Ok(())
}

/// Refuses to save the live files into the live session when they belong to
/// another account than the one saved there, e.g. after a login by hand.
fn check_account(store: &Store, paths: &Paths, active: &str, force: bool) -> Result<(), String> {
    if force {
        return Ok(());
    }
    let live = read_optional(paths.claude_json())?.unwrap_or_default();
    let saved = store.file(active, ".claude.json")?.unwrap_or_default();
    match (edits::account_uuid(&live), edits::account_uuid(&saved)) {
        (Some(live_uuid), Some(saved_uuid)) if live_uuid != saved_uuid => Err(format!(
            "Claude Code is logged in to {} but session '{active}' belongs to {}. \
             Saving would overwrite '{active}' with the other account; \
             run again with --force to do so.",
            edits::account_email(&live).unwrap_or(live_uuid),
            edits::account_email(&saved).unwrap_or(saved_uuid),
        )),
        _ => Ok(()),
    }
}

fn list(store: &Store, paths: &Paths) -> Result<(), String> {
    let active = store.active()?;
    let names = store.list()?;
    let width = names.iter().map(String::len).max().unwrap_or(0);
    for name in names {
        // The live session's saved copy may be stale: describe the live files.
        let (claude_json, settings) = if name == active {
            (
                read_optional(paths.claude_json())?,
                read_optional(paths.settings())?,
            )
        } else {
            (
                store.file(&name, ".claude.json")?,
                store.file(&name, "settings.json")?,
            )
        };
        let label = match settings.as_deref().and_then(edits::provider_of) {
            Some(provider) => provider.name.to_string(),
            None => claude_json
                .as_deref()
                .and_then(edits::account_email)
                .unwrap_or_else(|| "not logged in".into()),
        };
        let marker = if name == active { '*' } else { ' ' };
        println!("{marker} {name:<width$}  {label}");
    }
    Ok(())
}

fn remove(store: &Store, name: &str) -> Result<(), String> {
    validate_name(name)?;
    if name == store.active()? {
        return Err(format!(
            "'{name}' is live; load another session before removing it"
        ));
    }
    if !store.exists(name) {
        return Err(format!("no session named '{name}'"));
    }
    store.remove(name)?;
    println!("Removed '{name}'.");
    Ok(())
}

/// Reads the API key from stdin, hiding it when stdin is a terminal.
/// Asks which provider to use, with the arrow-key menu.
fn choose_provider() -> Result<&'static Provider, String> {
    if !std::io::stdin().is_terminal() {
        let ids: Vec<&str> = PROVIDERS.iter().map(|provider| provider.id).collect();
        return Err(format!(
            "--byok shows a menu, which needs a terminal; \
             use --byok=<provider> with one of: {}",
            ids.join(", ")
        ));
    }
    let names: Vec<&str> = PROVIDERS.iter().map(|provider| provider.name).collect();
    let title = "Which provider? (↑/↓, Enter; q to cancel)";
    match menu::choose_on_terminal(title, &names)? {
        Some(index) => Ok(&PROVIDERS[index]),
        None => Err("cancelled".into()),
    }
}

/// Reads the API key from stdin, hiding it when stdin is a terminal.
fn read_api_key(provider: &str) -> Result<String, String> {
    let stdin = std::io::stdin();
    let terminal = stdin.is_terminal();
    if terminal {
        eprint!("{provider} API key: ");
        let _ = Process::new("stty").arg("-echo").status();
    }
    let mut line = String::new();
    let result = stdin.lock().read_line(&mut line);
    if terminal {
        let _ = Process::new("stty").arg("echo").status();
        eprintln!();
    }
    result.map_err(|err| format!("reading the API key: {err}"))?;
    let key = line.trim();
    if key.is_empty() {
        return Err("no API key given".into());
    }
    Ok(key.to_string())
}
