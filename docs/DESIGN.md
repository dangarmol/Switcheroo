# Switcheroo design

Switcheroo is a small Rust CLI that keeps several Claude Code sessions on one
machine (a Linux VM, a Coder workspace used through VSCodium, or a Mac) and
swaps between them: a personal account, a work account, an API key from
another provider. Only one session is live at a time.

## Scope

- Linux and macOS (no Windows support).
- Dependencies: `serde_json` (with `preserve_order`), `clap` (derive) and
  `clap_complete` for arguments and shell completion. Dev-only: `tempfile`.

## The idea: whole-state swaps

Claude Code (CLI and VSCodium/Coder extension alike) keeps its state in three
files. A session is a copy of those three files. Switching sessions saves the
live files into the current session and copies the other session's files in.

| Live file | Holds |
|---|---|
| `~/.claude/.credentials.json` | OAuth access/refresh tokens |
| `~/.claude.json` | Logged-in account, per-project history, caches |
| `~/.claude/settings.json` | Settings, including `env` (used for API keys) |

With `CLAUDE_CONFIG_DIR=X` set, the files are `X/.credentials.json`,
`X/.claude.json` and `X/settings.json`.

Because the whole files move, each session has its own project history and
settings. Saving the live state on every switch also keeps the rotating OAuth
refresh tokens current, so switching back always works.

A file missing from the live state is missing from the saved session, and
loading that session removes the live file: the saved copy is an exact mirror.

### macOS

On macOS Claude Code keeps its OAuth credentials in the login Keychain instead
of `.credentials.json`: a generic password with service
`Claude Code-credentials` and the user's login name (`$USER`) as account. The
other two files are where they are on Linux. Switcheroo reads and writes that
item with the `security` tool that ships with macOS, so no dependency is added,
and saves it in the session as `.credentials.json` like on Linux.

- Writing goes through `security -i`, which reads the command from stdin, so
  the credentials never appear in the process list. The value is read back
  afterwards to confirm the write.
- The first time, macOS asks whether `security` may read the item; "Always
  Allow" avoids the prompt on later switches.
- With `CLAUDE_CONFIG_DIR` set, Claude Code uses a differently named item;
  Switcheroo refuses that case on macOS for now.
- Unit tests run against a fake `security` script on both platforms, and CI
  lints the macOS build for both architectures. The integration tests are
  Linux-only: on macOS a fake home does not redirect the Keychain, so they
  would touch the real Claude Code login.
- On a real Mac, `scripts/macos-keychain-check.sh <binary>` runs the binary
  against the real `security` tool and login keychain, using a throwaway
  account name so Claude Code's own item is never touched.

## Storage

```
$XDG_CONFIG_HOME/switcheroo/        (default ~/.config/switcheroo, 0700)
  active                            name of the live session
  sessions/<name>/                  0700
    .credentials.json .claude.json settings.json   (0600, whichever exist)
```

Session names: `[A-Za-z0-9_-]{1,32}`. Anything else (including `..`, `/`) is rejected.

Every write is atomic: write a temp file with mode 0600 in the same directory,
`fsync`, then `rename` over the target.

## Commands

| Command | Effect |
|---|---|
| `setup <name>` | First command, run once. Saves the live state as session `<name>` and marks it live. |
| `new <name>` | Saves the live state into the live session, then logs out locally so Claude Code shows its login screen: removes `.credentials.json`, the `oauthAccount` key of `.claude.json` and every provider `env` key of `settings.json`. Log in through the extension or `claude /login`; the new login belongs to `<name>` and is saved by the next `new` or `load`. Nothing is logged out on Anthropic's side. |
| `new <name> --byok[=<provider>] [--model M]` | Like `new`, but for an API key (bring your own key). Without a provider, an arrow-key menu asks for one. Then reads the key from stdin (hidden on a terminal; never argv, so it stays out of shell history) and writes the provider's `env` keys. |
| `new <name> --selfhosted <URL> [--model M]` | Like `new`, but for a self-hosted server. Reads an optional key from stdin like `--byok`, asks the server for its models and writes its `env` keys. |
| `load <name>` | Saves the live state into the live session, then copies `<name>` in. |
| `list` | Sessions with their account email, provider or self-hosted model, live one marked. |
| `list --usage` | Also each claude.ai login's 5-hour and weekly limits. See [Plan limits](#plan-limits). |
| `current` | The live session. |
| `remove <name>` | Deletes a session that isn't live. |

`new` and `load` end by reminding the user to reload the VSCodium/Coder window
and restart running `claude` sessions.

`new` and `load` are the only places where Switcheroo edits inside a file
rather than copying it, and only to prepare an empty session.

### Shell completion

`src/cli.rs` declares the commands with clap's derive API, and
`clap_complete`'s dynamic completion answers the shell from the binary itself:
the startup line `source <(COMPLETE=zsh switcheroo)` registers a script that
calls `switcheroo` with `COMPLETE` set on every Tab. That way `load` and
`remove` complete the saved session names, read from the store (nothing when
it cannot be read), and `--byok=` completes the provider ids. Dynamic
completion sits behind clap_complete's `unstable-dynamic` feature, so its API
may change between clap versions; `Cargo.lock` pins it.

The zsh script registers itself with `compdef`, which exists only once
`compinit` has run: most frameworks run it, a bare `.zshrc` does not, and
Ubuntu's global zshrc does while macOS's does not. Fish loads completions on
demand from `~/.config/fish/completions/`, so its script goes in a file there
rather than in `config.fish`.

`tests/shell-completion.sh` checks each shell set up exactly as the README
says, in a throwaway home: fish through its own `complete -C`, zsh and bash by
calling the function the shell registered (their completion widgets need a
terminal). It runs zsh without global rc files, so a missing `compinit` fails
it as it would on macOS.

### Providers (`--byok`)

`src/providers.rs` holds one row per provider, with data only: an id, a menu
name, the base URL, which `env` key carries the API key, and other settings.
The values come from each provider's own Claude Code guide. Adding a provider
means adding a row.

Claude Code's model picker shows whatever the model slots name, so each row
fills them by tier: the strongest model the plan includes under Opus and
Fable, the cheapest under Haiku. Several guides put one model in every slot,
which leaves no choice in the picker, and an unset Fable slot shows
Anthropic's Fable, which the provider can't serve. Where a row departs from
its guide, a comment says why.

- Anthropic itself takes the key in `ANTHROPIC_API_KEY` and needs no base URL.
  Every other provider takes it in `ANTHROPIC_AUTH_TOKEN` with an
  `ANTHROPIC_BASE_URL`.
- Providers with several plans (different URLs and key types) get one row per
  plan.
- `--model M` replaces every model setting a provider sets, or sets
  `ANTHROPIC_MODEL` if it sets none. Provider model names change every few
  months; this keeps a stale default from blocking anyone.
- Writing a provider's keys first removes every key any provider sets, so
  switching provider never leaves stray settings behind.
- Amazon Bedrock and Google Vertex AI are not providers here: they
  authenticate with cloud credentials, not a pasted key.

The menu (`src/menu.rs`) puts the terminal in raw mode with `stty` and redraws
itself with ANSI escape codes: no dependency. Its logic runs on any byte
stream, so unit tests feed it key presses. Without a terminal, `--byok` alone
fails and lists the provider ids to use with `--byok=<provider>`.

### Self-hosted servers (`--selfhosted`)

`src/selfhosted.rs` covers servers on the user's own network, chiefly
llama.cpp's `llama-server`, whose Anthropic Messages API (`/v1/messages`)
Claude Code uses directly. Unlike a provider, the URL and the models are the
user's, so Switcheroo asks the server:

- `GET <URL>/v1/models` (the OpenAI-style list most servers have) gives the
  models. One model is used as is; several are offered in the arrow-key menu,
  or `--model` names one. Without a terminal and with several models, `new`
  fails and lists them.
- llama.cpp's `GET <URL>/props` gives the context size (`n_ctx`), written as
  `CLAUDE_CODE_AUTO_COMPACT_WINDOW` so Claude Code compacts before the server's
  context overflows. In router mode (`--models-dir`), each model in the list
  has a status, and asking `/props` about a model that is not loaded would
  load it. Switcheroo asks only about a loaded model, with `autoload=false`,
  and otherwise leaves the setting out with a warning.

The session gets `ANTHROPIC_BASE_URL` (the server root: a trailing `/` or
`/v1` is dropped, since Claude Code adds `/v1/messages`),
`ANTHROPIC_AUTH_TOKEN`, and the model in every model setting. A token is always
written, `no-key` when the server takes none: without one, Claude Code would
keep using the claude.ai login. The keys are all provider keys, so leaving the
session clears them like any provider's. `list` shows any base URL that no
provider uses as `Self-hosted: <model> at <URL>`.

Requests go through the system `curl`, as the Keychain goes through
`security`: no HTTP dependency. The token reaches `curl` on stdin
(`--config -`), never on its command line.

## Plan limits

`src/usage.rs` gets the numbers for `list --usage` from
`GET https://api.anthropic.com/api/oauth/usage`, the endpoint Claude Code asks.
It is undocumented and may change. When it fails, `list` falls back to
`cachedUsageUtilization`, the copy Claude Code keeps in `.claude.json`, shown
with its age and only if it belongs to the session's account.

Access tokens last a few hours, so a saved session's has usually expired.
Switcheroo then renews it like Claude Code does and saves the new tokens in the
session before using them, because the old refresh token may stop working. It
never renews the live login, nor a saved copy of it: a running Claude Code
holds that one in memory and renews it itself. Plain `list` stays offline.

`logged out` is shown only when certain: no login, a refresh token past its
expiry, or a renewal refused with `invalid_grant`. A saved login whose access
token is rejected (401) is renewed to find out. Anything else, such as no
connection, a 429 or another error, is shown with a `?`.

`src/table.rs` aligns the columns and colours them, only on a terminal and
without `NO_COLOR`.

## Safety check

Before saving the live state into the live session, `new` and `load` compare
`oauthAccount.accountUuid` of the live `.claude.json` with the saved copy. If
both exist and differ, someone logged in to another account by hand, and
saving would overwrite the session with the wrong account: Switcheroo refuses
and names the account it found. `--force` saves anyway.

## Known risks

- A Claude Code process still running after a switch keeps the old session in
  memory and may write it back to the live files (refreshed tokens, project
  history). Reloading the window after switching avoids this; the safety check
  catches the account case.
- `list --usage` may lose a saved login, which then needs a new `/login`, if it
  is killed between the renewal and the save, or runs at the same time as
  another `list --usage` or a `load` of that session.
- Secrets are stored in plain files with mode 0600, the same protection Claude
  Code gives its own credentials on Linux.

## Test strategy

Written test-first.

- **Unit tests** (in modules): name validation; argument parsing; path
  resolution with and without `CLAUDE_CONFIG_DIR`; atomic write sets mode
  0600 and leaves no temp file; logging out removes `oauthAccount` and the
  provider `env` keys and keeps every other key in order; adding provider keys
  creates `env` when missing and replaces a previous provider's keys; the
  provider table is consistent; the menu's key handling and drawing; a
  self-hosted server's URL, model list and `/props` replies, which `/props`
  is safe to ask, and the settings it gets.
- **Integration tests** (`tests/`): run the real binary
  (`CARGO_BIN_EXE_switcheroo`) with `HOME`, `XDG_CONFIG_HOME` and
  `CLAUDE_CONFIG_DIR` pointed at a temp dir holding fake Claude files. Cases:
  `setup` then `setup` again refuses; `new` and `load` before `setup` refuse;
  `new` → fake login → `load` back restores the first session byte for byte;
  token refreshed while live is kept after switching away and back; missing
  live files are mirrored as missing; API key session round trip and the key
  never appearing in stdout/stderr; `--byok` without a terminal; safety check refuses and `--force`
  overrides; `remove` refuses the live session; mode of every written file
  and directory; completion scripts for bash, zsh and fish, and completion of
  commands, options, provider ids and session names (asked the way the fish
  script asks); `--selfhosted` against a fake llama-server (a `TcpListener`
  thread in the test, reached through the real `curl`): one model, a router
  with loaded and unloaded models, the key sent but never printed, several
  models without a terminal, an unknown `--model`, a server that is down or
  answers with an error, each failure leaving everything as it was;
  `list --usage` against a fake `curl` script on `PATH`: current numbers, an
  expired saved login renewed and saved, a failed renewal leaving it as it was
  and showing cached numbers, a refused renewal told apart from being offline,
  rate limited or misunderstood, the live login never renewed, tokens kept off
  the command line and out of the output, plain `list` staying offline.
- Every path comes from those environment variables, so no test can touch the
  real `~/.claude`.
- CI runs fmt, clippy (`-D warnings`), tests as a non-root user, the shell
  completion check in bash, zsh and fish, coverage,
  dependency audit, release build and the GitLab SAST and secret-detection
  scanners.
