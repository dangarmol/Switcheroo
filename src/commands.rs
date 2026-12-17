//! What each command does.

use std::io::{BufRead, IsTerminal};
use std::process::Command as Process;

use crate::cli::Command;
use crate::edits;
use crate::fsutil::{read_optional, write_private};
use crate::menu;
use crate::paths::Paths;
use crate::providers::{PROVIDERS, Provider};
use crate::selfhosted;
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
            selfhosted,
            model,
            force,
        } => {
            let backend = match (byok, selfhosted) {
                (Some(provider), _) => Some(Backend::Provider(provider)),
                (None, Some(url)) => Some(Backend::SelfHosted(url)),
                (None, None) => None,
            };
            new(&store, paths, &name, backend, model.as_deref(), force)
        }
        Command::Load { name, force } => load(&store, paths, &name, force),
        Command::List => list(&store, paths),
        Command::Current => {
            println!("{}", store.active()?);
            Ok(())
        }
        Command::Remove { name } => remove(&store, &name),
    }
}

/// What a new session talks to instead of a claude.ai login.
enum Backend {
    /// `--byok=<provider>`, or `--byok` alone: ask with the menu.
    Provider(Option<&'static Provider>),
    /// `--selfhosted <URL>`.
    SelfHosted(String),
}

/// The `env` settings a backend needs, and its name for the user.
struct BackendEnv {
    env: Vec<(&'static str, String)>,
    label: String,
}

/// Works out `backend`'s settings, asking for what they need: the provider,
/// the key, the model.
fn backend_env(backend: Backend, model: Option<&str>) -> Result<BackendEnv, String> {
    match backend {
        Backend::Provider(provider) => {
            let provider = match provider {
                Some(provider) => provider,
                None => choose_provider()?,
            };
            let key = read_secret(&format!("{} API key: ", provider.name))?;
            if key.is_empty() {
                return Err("no API key given".into());
            }
            Ok(BackendEnv {
                env: provider.env(&key, model),
                label: provider.name.to_string(),
            })
        }
        Backend::SelfHosted(url) => self_hosted_env(&url, model),
    }
}

fn self_hosted_env(url: &str, model: Option<&str>) -> Result<BackendEnv, String> {
    let key = read_secret("API key (Enter if the server takes none): ")?;
    let token = if key.is_empty() {
        selfhosted::NO_KEY
    } else {
        &key
    };
    let models_url = format!("{url}/v1/models");
    let models = selfhosted::parse_models(&selfhosted::get(&models_url, token)?)
        .map_err(|err| format!("{models_url}: {err}"))?;
    let model = choose_model(&models, model)?;

    let context = selfhosted::props_url(url, model)
        .and_then(|props| selfhosted::get(&props, token).ok())
        .and_then(|reply| selfhosted::parse_context(&reply));
    if context.is_none() {
        eprintln!(
            "Could not read the context size of {} from the server \
             (it is read only from a loaded llama.cpp model); \
             Claude Code will assume its own.",
            model.id
        );
    }
    Ok(BackendEnv {
        env: selfhosted::env(url, token, &model.id, context),
        label: selfhosted::label(&model.id, url),
    })
}

/// `wanted` from the server's models, the only one, or one chosen with the
/// arrow-key menu.
fn choose_model<'a>(
    models: &'a [selfhosted::Model],
    wanted: Option<&str>,
) -> Result<&'a selfhosted::Model, String> {
    let ids = || {
        let ids: Vec<&str> = models.iter().map(|model| model.id.as_str()).collect();
        ids.join(", ")
    };
    if let Some(wanted) = wanted {
        return models
            .iter()
            .find(|model| model.id == wanted)
            .ok_or_else(|| format!("the server has no model {wanted:?}; it has: {}", ids()));
    }
    match models {
        [] => Err("the server lists no models".into()),
        [model] => Ok(model),
        _ if !std::io::stdin().is_terminal() => Err(format!(
            "the server has several models, and choosing one needs a terminal; \
             use --model with one of: {}",
            ids()
        )),
        _ => {
            let names: Vec<String> = models
                .iter()
                .map(|model| match model.status.as_deref() {
                    Some(status) if status != "loaded" => format!("{} ({status})", model.id),
                    _ => model.id.clone(),
                })
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let title = "Which model? (↑/↓, Enter; q to cancel)";
            match menu::choose_on_terminal(title, &names)? {
                Some(index) => Ok(&models[index]),
                None => Err("cancelled".into()),
            }
        }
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
    backend: Option<Backend>,
    model: Option<&str>,
    force: bool,
) -> Result<(), String> {
    validate_name(name)?;
    let active = store.active()?;
    if store.exists(name) {
        return Err(format!("session '{name}' already exists"));
    }
    check_account(store, paths, &active, force)?;

    // Work out every change, including asking for the key and the model,
    // before touching anything.
    let backend = backend
        .map(|backend| backend_env(backend, model))
        .transpose()?;
    let claude_json = read_optional(&paths.claude_json)?
        .map(|bytes| edits::log_out(&bytes))
        .transpose()?;
    let settings = read_optional(&paths.settings)?;
    let settings = match &backend {
        Some(backend) => Some(edits::add_provider_env(settings.as_deref(), &backend.env)?),
        None => settings
            .map(|bytes| edits::remove_provider_env(&bytes))
            .transpose()?,
    };

    store.save_live(&active, paths)?;
    store.create(name)?;
    paths.credentials.remove()?;
    if let Some(bytes) = claude_json {
        write_private(&paths.claude_json, &bytes)?;
    }
    if let Some(bytes) = settings {
        write_private(&paths.settings, &bytes)?;
    }
    store.set_active(name)?;

    if let Some(backend) = backend {
        println!(
            "Saved '{active}' and started session '{name}' with {}.",
            backend.label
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
    let live = read_optional(&paths.claude_json)?.unwrap_or_default();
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
                read_optional(&paths.claude_json)?,
                read_optional(&paths.settings)?,
            )
        } else {
            (
                store.file(&name, ".claude.json")?,
                store.file(&name, "settings.json")?,
            )
        };
        let settings = settings.as_deref();
        let label = match settings.and_then(edits::provider_of) {
            Some(provider) => provider.name.to_string(),
            None => settings
                .and_then(edits::selfhosted_of)
                .or_else(|| claude_json.as_deref().and_then(edits::account_email))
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

/// Reads a line from stdin, such as an API key, hiding it when stdin is a
/// terminal. Empty when nothing was typed.
fn read_secret(prompt: &str) -> Result<String, String> {
    let stdin = std::io::stdin();
    let terminal = stdin.is_terminal();
    if terminal {
        eprint!("{prompt}");
        let _ = Process::new("stty").arg("-echo").status();
    }
    let mut line = String::new();
    let result = stdin.lock().read_line(&mut line);
    if terminal {
        let _ = Process::new("stty").arg("echo").status();
        eprintln!();
    }
    result.map_err(|err| format!("reading the API key: {err}"))?;
    Ok(line.trim().to_string())
}
