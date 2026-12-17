# TODO

Ideas for after v1 (Linux, one active profile at a time).

## macOS support

On macOS Claude Code keeps its OAuth tokens in the login Keychain (service
`Claude Code-credentials`), not in `~/.claude/.credentials.json`. Supporting
it means reading and writing that Keychain item, most simply by calling the
`security` tool (`find-generic-password` / `add-generic-password -U`) so no
new dependency is needed. The rest of the design (`~/.claude.json`,
`settings.json`, profiles, backups) works unchanged.

## Other providers

Any provider with an Anthropic-compatible endpoint works like DeepSeek: a few
`env` keys in `settings.json`. Candidates: Moonshot (Kimi), Zhipu/Z.ai (GLM),
Alibaba (Qwen), MiniMax, a plain Anthropic API key, Amazon Bedrock, Google
Vertex AI, a LiteLLM proxy. A generic `new <name> --env KEY=VALUE` would cover
them all without per-provider code.

## Several accounts at once (`switcheroo pin <name>`)

The extension reads a per-workspace `claudeCode.environmentVariables` setting.
Pointing a workspace at its own `CLAUDE_CONFIG_DIR` (one directory per profile)
would let different projects use different accounts at the same time, instead
of switching globally. A `pin <name>` command could create that directory from
a profile and write the workspace setting.
