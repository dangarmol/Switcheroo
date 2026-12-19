# Switcheroo

Switch Claude Code between saved sessions on Linux and macOS, including the
VSCodium and Coder extensions: your personal and work logins, and API keys
from other providers (bring your own key). On macOS the login lives in the
Keychain; the first switch asks whether `security` may read it.

![switcheroo list --usage with three Claude Code logins, a DeepSeek key and a Qwen key](docs/list-usage.png)

> Status: in development. See [docs/DESIGN.md](docs/DESIGN.md).

## Install

With a [Rust toolchain](https://rustup.rs) (1.85 or newer), build and install
the latest version:

```sh
cargo install --locked --git https://github.com/dangarmol/Switcheroo
```

Cargo puts the binary in `~/.cargo/bin`, which rustup adds to your `PATH`. Run
`switcheroo --version` to check the install, and the same command again to
update. For a given version, add `--tag v<version>`, such as `--tag v0.3.1`.
`list --usage` also needs `curl`, which most systems already have.

### Shell completion

Optional, but worth the minute: Tab then completes commands, options, provider
ids and your session names. Set it up once for your shell and open a new shell
afterwards.

In bash, add this to `~/.bashrc`:

```sh
source <(COMPLETE=bash switcheroo)
```

In zsh, add this to `~/.zshrc`, after `compinit`. Frameworks like oh-my-zsh run
`compinit` for you; without one, add its line too:

```sh
autoload -Uz compinit && compinit
source <(COMPLETE=zsh switcheroo)
```

In fish, run this once; it writes a file, so there is nothing to add to your
config:

```sh
mkdir -p ~/.config/fish/completions
COMPLETE=fish switcheroo > ~/.config/fish/completions/switcheroo.fish
```

None of these needs updating later: the shell asks `switcheroo` itself on each
Tab, so new sessions complete right away. In zsh, a missing `compinit` shows up
as `command not found: compdef` when the shell starts.

## Usage

```sh
# Once: name the session you are logged into now
switcheroo setup personal

# Start a second session, then log in from the extension or with `claude /login`
switcheroo new work

# A session with your own API key: pick the provider from a menu (↑/↓, Enter),
# then paste the key (it is hidden, and never on the command line)
switcheroo new deepseek --byok

# Switch any time, then reload the VSCodium/Coder window
switcheroo load personal
switcheroo list

# Also show how much of each account's 5-hour and weekly limits is used
switcheroo list --usage
```

Each session is a full copy of Claude Code's files (`~/.claude.json`,
`~/.claude/.credentials.json`, `~/.claude/settings.json`), so each one keeps
its own login, settings and project history. `new` and `load` always save the
live session first.

`list --usage` asks Anthropic with each session's own login, through `curl`.
Logins of sessions you are not using expire after a few hours, so it renews
and saves those first; the live one it leaves to Claude Code. Claude Code also
keeps the live login's limits up to date, and Anthropic allows each account
only a few requests, so while its copy is under 10 minutes old `list --usage`
shows that one instead of asking. API-key and self-hosted sessions show `-`.

Each limit shows how much is used (green, yellow from 50%, orange
from 70%, red from 90%, purple when used up) and, after `↻`, the time until it
resets. The status says what it found:

| Status | Meaning |
|---|---|
| `✓ current` | The limits are Anthropic's current numbers, or, with an age, Claude Code's copy from the last 10 minutes. |
| `✗ logged out` | There is no login, or Anthropic refused to renew it: log in again. |
| `! login expired`, `! login rejected` | The login in use needs renewing; Claude Code does that when you next use it. |
| `? offline`, `? too many requests`, `? error` | It could not check. The login may be fine. |

In every case but `✓ current`, the limits are the last ones Claude Code saw on
this machine, and the status says how old they are. `? reset` is a limit that
has started again since then. Colours show only in a terminal; set `NO_COLOR`
to turn them off.

## Bring your own key

`switcheroo new <name> --byok` shows a menu of providers. To skip the menu,
for example in a script, name the provider: `--byok=<provider>`. The key is
then read from stdin:

```sh
echo "$DEEPSEEK_KEY" | switcheroo new deepseek --byok=deepseek
```

| Provider | `--byok=` | Key from |
|---|---|---|
| Anthropic API key | `anthropic` | [Claude Console](https://console.anthropic.com) |
| DeepSeek | `deepseek` | [DeepSeek Platform](https://platform.deepseek.com) |
| Kimi (Moonshot API) | `kimi` | [Kimi Platform](https://platform.kimi.ai) |
| GLM (Z.ai Coding Plan) | `glm` | [Z.ai](https://z.ai), a Coding Plan key |
| Qwen (Alibaba Coding Plan) | `qwen` | [Alibaba Model Studio](https://www.alibabacloud.com/help/en/model-studio/claude-code), a Coding Plan key |
| Qwen (Alibaba Token Plan) | `qwen-token` | [Alibaba Model Studio](https://www.alibabacloud.com/help/en/model-studio/claude-code), a Token Plan key |
| MiniMax (M Plan) | `minimax` | [MiniMax](https://platform.minimax.io), an M Plan key |

Each provider gets the settings from its own Claude Code guide, including
which models to use. Model names change often: `--model <name>` uses that
model instead of the provider's defaults.

## Self-hosted models

`switcheroo new <name> --selfhosted <URL>` starts a session on your own
server: llama.cpp's `llama-server`, or any server that speaks the Anthropic
Messages API and lists its models at `/v1/models`. Give the server's root URL.
Switcheroo then:

1. asks for the API key: press Enter if the server runs without `--api-key`;
2. lists the server's models in a menu (`--model <id>` picks one instead, for
   scripts), and uses the one you pick for every Claude Code model slot;
3. reads the model's context size from llama.cpp, so Claude Code compacts the
   conversation before it overflows. In router mode it does this only for a
   model that is already loaded: it never makes the server load one.

```sh
switcheroo new local --selfhosted http://llm.lan:8080
echo "$LLAMA_KEY" | switcheroo new local --selfhosted http://llm.lan:8080 --model qwen3-coder
```

Switcheroo talks to the server with `curl`. On the server, use a recent
llama.cpp build (the Messages API arrived in early 2026), a model that can
call tools, and a large context (`--ctx-size 65536` or more): Claude Code's
system prompt and tools alone fill much of a 32k context.

## Development

Development happens in an Ubuntu container, so no Rust toolchain is needed
on the host. `scripts/dev` builds the image on first use and runs any command
in it:

```sh
scripts/dev cargo test
scripts/dev cargo clippy --all-targets -- -D warnings
scripts/dev tests/shell-completion.sh target/debug/switcheroo   # Tab in bash, zsh, fish
scripts/dev scripts/build-release   # release binaries in dist/
scripts/dev bash         # a shell in the container
```

A release is a version tag, `v1.2.3`, on a commit that bumps the version in
`Cargo.toml` to match. The CI pipeline (`.gitlab-ci.yml`) then builds the
binaries and checks the Linux one on clean distro images.
