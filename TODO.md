# TODO

Ideas for after v1 (Linux, one active profile at a time).

## macOS support

On macOS Claude Code keeps its OAuth tokens in the login Keychain (service
`Claude Code-credentials`), not in `~/.claude/.credentials.json`. Supporting
it means reading and writing that Keychain item, most simply by calling the
`security` tool (`find-generic-password` / `add-generic-password -U`) so no
new dependency is needed. The rest of the design (`~/.claude.json`,
`settings.json`, profiles, backups) works unchanged.

## More providers

`--byok` covers the providers with a fixed URL. Still open:

- Plans whose URL holds an account value, like Alibaba pay-as-you-go
  (`https://{WorkspaceId}...`), and China-region endpoints: the menu could ask
  for the value.
- Kimi Code (the subscription, not the API platform): `https://api.kimi.ai/coding/`
  with `ANTHROPIC_API_KEY`. Its model setup needs checking first.
- A custom provider (a LiteLLM proxy, a local model): ask for base URL and key.
- Amazon Bedrock and Google Vertex AI log in with cloud credentials rather than
  a key, so they need their own flow.

## Several accounts at once (`switcheroo pin <name>`)

The extension reads a per-workspace `claudeCode.environmentVariables` setting.
Pointing a workspace at its own `CLAUDE_CONFIG_DIR` (one directory per profile)
would let different projects use different accounts at the same time, instead
of switching globally. A `pin <name>` command could create that directory from
a profile and write the workspace setting.
