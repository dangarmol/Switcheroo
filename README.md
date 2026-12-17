# Switcheroo

Switch Claude Code between saved logins (personal, work, DeepSeek) on Linux,
including the VSCodium and Coder extensions.

> Status: in development. See [docs/DESIGN.md](docs/DESIGN.md) and [TODO.md](TODO.md).

## Usage

```sh
# Once: name the session you are logged into now
switcheroo setup personal

# Start a second session, then log in from the extension or with `claude /login`
switcheroo new work

# A DeepSeek session (the key is read from stdin, never from the command line)
switcheroo new deepseek --deepseek

# Switch any time, then reload the VSCodium/Coder window
switcheroo load personal
switcheroo list
```

Each session is a full copy of Claude Code's files (`~/.claude.json`,
`~/.claude/.credentials.json`, `~/.claude/settings.json`), so each one keeps
its own login, settings and project history. `new` and `load` always save the
live session first.

## Install

```sh
cargo install --git https://gitlab.casagarmol.net/Homelab/Switcheroo.git
```

## Development

Development happens in an Ubuntu container, so no Rust toolchain is needed
on the host. `scripts/dev` builds the image on first use and runs any command
in it:

```sh
scripts/dev cargo test
scripts/dev cargo clippy --all-targets -- -D warnings
scripts/dev bash         # a shell in the container
```
