# TODO

Ideas for after v1 (one active session at a time).

## macOS with `CLAUDE_CONFIG_DIR`

With a custom config dir Claude Code names its Keychain item differently.
Find out the naming and support it.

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
