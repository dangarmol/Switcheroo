# Switcheroo

Switch Claude Code between saved sessions on Linux and macOS, including the
VSCodium and Coder extensions: your personal and work logins, and API keys
from other providers (bring your own key). On macOS the login lives in the
Keychain; the first switch asks whether `security` may read it.

> Status: in development. See [docs/DESIGN.md](docs/DESIGN.md).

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
```

Each session is a full copy of Claude Code's files (`~/.claude.json`,
`~/.claude/.credentials.json`, `~/.claude/settings.json`), so each one keeps
its own login, settings and project history. `new` and `load` always save the
live session first.

## Shell completion

Tab completes commands, options, provider ids and your session names. Set it
up once for your shell, then open a new shell:

```sh
# bash: add to ~/.bashrc
source <(COMPLETE=bash switcheroo)

# zsh: add to ~/.zshrc, after compinit. Frameworks like oh-my-zsh run
# compinit for you; otherwise add its line too.
autoload -Uz compinit && compinit
source <(COMPLETE=zsh switcheroo)

# fish: run once
COMPLETE=fish switcheroo > ~/.config/fish/completions/switcheroo.fish
```

None of these needs updating later: the shell asks `switcheroo` itself on
each Tab, so new sessions complete right away. In zsh, a missing compinit
shows as `command not found: compdef` when the shell starts.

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

## Install

### Prebuilt binary

The [latest release](https://github.com/dangarmol/Switcheroo/-/releases/permalink/latest)
has binaries for Linux on x86_64 (static, so any distribution) and macOS on
Apple silicon; no Rust needed. The repository is private, so download with
[`glab`](https://gitlab.com/gitlab-org/cli), logged in to github.com:

```sh
binary=switcheroo-x86_64-unknown-linux-musl   # macOS: switcheroo-aarch64-apple-darwin
glab release download -R github.com/dangarmol/Switcheroo \
    --asset-name "$binary" --asset-name SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS  # macOS: shasum -a 256 --check --ignore-missing SHA256SUMS
install -m 755 "$binary" ~/.local/bin/switcheroo
```

Run the same commands again to update. Only the latest release keeps its
binaries: for an older version, build it from source with `--tag v<version>`
below. On macOS, a binary downloaded with a browser instead is quarantined:
clear that with `xattr -d com.apple.quarantine switcheroo-aarch64-apple-darwin`.

### From source

With a Rust toolchain, install over SSH, with the same key you use for
`git clone`:

```sh
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --locked \
    --git https://github.com/dangarmol/Switcheroo.git
```

`CARGO_NET_GIT_FETCH_WITH_CLI` makes Cargo fetch with the `git` command, which
reads `~/.ssh/config` and your key files; Cargo's built-in git only asks the
SSH agent. To make it permanent, add this to `~/.cargo/config.toml`:

```toml
[net]
git-fetch-with-cli = true
```

Run the same command again to update.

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

A release is a version tag: pushing `v1.2.3` runs the pipeline, which builds
the binaries, checks the Linux one on clean distro images, and publishes the
release. New tags must bump the version in `Cargo.toml` to match.
