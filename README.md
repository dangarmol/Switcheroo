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

Tab completes commands, options, provider ids and your session names. Add the
line for your shell to its startup file:

```sh
source <(COMPLETE=zsh switcheroo)     # ~/.zshrc
source <(COMPLETE=bash switcheroo)    # ~/.bashrc
COMPLETE=fish switcheroo | source     # ~/.config/fish/config.fish
```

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

## Install

The repository is private, so install over SSH, with the same key you use
for `git clone`:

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
scripts/dev bash         # a shell in the container
```
