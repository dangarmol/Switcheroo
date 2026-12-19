//! What each command does.

use std::io::{BufRead, IsTerminal};
use std::process::Command as Process;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cli::Command;
use crate::edits;
use crate::fsutil::{read_optional, write_private};
use crate::menu;
use crate::paths::Paths;
use crate::providers::{PROVIDERS, Provider};
use crate::selfhosted;
use crate::store::{Store, validate_name};
use crate::table::{self, Cell, Style};
use crate::usage::{self, Limit, Login, Problem, Usage};

const CREDENTIALS: &str = ".credentials.json";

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
        Command::List { usage } => list(&store, paths, usage),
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

/// What `list` shows of a session.
struct Listed {
    name: String,
    live: bool,
    /// The account, provider or self-hosted model.
    label: String,
    /// Whether it uses a claude.ai login rather than an API key.
    claude_login: bool,
    claude_json: Option<Vec<u8>>,
}

impl Listed {
    fn read(store: &Store, paths: &Paths, name: String, live: bool) -> Result<Listed, String> {
        // The live session's saved copy may be stale: describe the live files.
        let (claude_json, settings) = if live {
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
        let backend = settings
            .and_then(edits::provider_of)
            .map(|provider| provider.name.to_string())
            .or_else(|| settings.and_then(edits::selfhosted_of));
        let claude_login = backend.is_none();
        let label = backend
            .or_else(|| claude_json.as_deref().and_then(edits::account_email))
            .unwrap_or_else(|| "not logged in".into());
        Ok(Listed {
            name,
            live,
            label,
            claude_login,
            claude_json,
        })
    }

    fn marker(&self) -> char {
        if self.live { '*' } else { ' ' }
    }
}

fn list(store: &Store, paths: &Paths, usage: bool) -> Result<(), String> {
    let active = store.active()?;
    let sessions = store
        .list()?
        .into_iter()
        .map(|name| {
            let live = name == active;
            Listed::read(store, paths, name, live)
        })
        .collect::<Result<Vec<Listed>, String>>()?;
    if usage {
        return list_usage(store, paths, &sessions);
    }
    let width = sessions.iter().map(|s| s.name.len()).max().unwrap_or(0);
    for session in &sessions {
        println!(
            "{} {:<width$}  {}",
            session.marker(),
            session.name,
            session.label
        );
    }
    Ok(())
}

fn list_usage(store: &Store, paths: &Paths, sessions: &[Listed]) -> Result<(), String> {
    let header = ["  NAME", "ACCOUNT", "SESSION (5H)", "WEEKLY", "STATUS"];
    let mut rows = vec![header.map(|title| Cell::new(title, Style::Dim))];
    let mut warnings = Vec::new();
    for session in sessions {
        let fresh = session
            .claude_json
            .as_deref()
            .filter(|_| session.live)
            .and_then(|claude_json| usage::fresh(claude_json, now_ms()));
        let (usage, status) = if !session.claude_login {
            (None, Cell::new("-", Style::Dim))
        } else if let Some((usage, fetched_at)) = fresh {
            let mut status = Cell::new("✓ current", Style::Green);
            status.0.push(age(fetched_at));
            (Some(usage), status)
        } else {
            match current_usage(store, paths, session) {
                Ok(usage) => (Some(usage), Cell::new("✓ current", Style::Green)),
                Err(problem) => {
                    if let Problem::Failed(err) = &problem {
                        warnings.push(format!("{}: {err}", session.name));
                    }
                    cached_usage(session, &problem)
                }
            }
        };
        let limit = |limit: fn(&Usage) -> Option<&Limit>| {
            usage::describe(usage.as_ref().and_then(limit), now_ms())
        };
        let style = if session.live {
            Style::Bold
        } else {
            Style::Plain
        };
        rows.push([
            Cell::new(format!("{} {}", session.marker(), session.name), style),
            Cell::new(&session.label, style),
            limit(|usage| usage.session.as_ref()),
            limit(|usage| usage.weekly.as_ref()),
            status,
        ]);
    }

    print!("{}", table::render(&rows, table::colours_wanted()));
    for warning in warnings {
        eprintln!("switcheroo: {warning}");
    }
    Ok(())
}

/// The last limits Claude Code saw, if any, and a status with their age.
fn cached_usage(session: &Listed, problem: &Problem) -> (Option<Usage>, Cell) {
    let (status, style) = problem.status();
    let mut status = Cell::new(status, style);
    let cached = session.claude_json.as_deref().and_then(usage::cached);
    let usage = cached.map(|(usage, fetched_at)| {
        status.0.push(age(fetched_at));
        usage
    });
    (usage, status)
}

/// How old cached usage is, as a part of a status.
fn age(fetched_at_ms: u64) -> (String, Style) {
    let age = usage::duration(now_ms().saturating_sub(fetched_at_ms) / 1000);
    (format!(" · {age} old"), Style::Dim)
}

/// Asks Anthropic for the limits of a session's claude.ai login. A saved login
/// that no longer works is renewed, and saved, first.
fn current_usage(store: &Store, paths: &Paths, session: &Listed) -> Result<Usage, Problem> {
    let live = paths.credentials.read()?;
    let live = live.as_deref().and_then(Login::parse);
    if session.live {
        // Claude Code keeps the live login in memory and renews it itself;
        // renewing it here could log it out.
        return live.ok_or(Problem::LoggedOut)?.usage(now_ms());
    }

    let saved = store.file(&session.name, CREDENTIALS)?;
    let saved = saved
        .as_deref()
        .and_then(Login::parse)
        .ok_or(Problem::LoggedOut)?;
    let in_use = live.is_some_and(|live| live.same_login(&saved));
    match saved.usage(now_ms()) {
        Err(Problem::Expired | Problem::Rejected) if !in_use => {
            let renewed = saved.renew(now_ms())?;
            store
                .write_file(&session.name, CREDENTIALS, &renewed.to_bytes())
                .map_err(|err| {
                    format!(
                        "renewed the login but could not save it, so it may need a new one: {err}"
                    )
                })?;
            renewed.usage(now_ms())
        }
        result => result,
    }
}

/// Unix time in milliseconds.
fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_millis() as u64)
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
