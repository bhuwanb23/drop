# Credential and Secret Policy (I5)

Source: response 21, Part 5, I5.

## Where secrets come from

Read from environment variables only:

| Variable | Use |
| --- | --- |
| `OLLAMA_HOST` | Ollama URL. Default `http://localhost:11434`. |
| `GITHUB_TOKEN` | Optional. SCSG GitHub advisory lookup. |

## Storage rules

Never write secrets to:

- `.agent/agent.db`
- log files or the action trace
- command-line arguments
- `.agent/config.toml`

## Subprocess environment filter (SEL, B37/B39)

PECL filters the environment before it starts any subprocess. It removes variables that match these patterns:

```text
*_KEY, *_TOKEN, *_SECRET, *_PASSWORD, *_PASS, *_CREDENTIAL, *_AUTH
```

Exception: a command family may need one credential (for example, git push needs a token). PECL keeps an explicit allow-list per command family.

## Remote Ollama host

Localhost is the default and needs no credential. A remote host with auth puts the token in the URL:

```text
http://user:token@host:11434
```

Treat that URL as a credential. Scrub it from logs.

## Related files

- `tools.md` — `run_command`, `install_package`.
- `../solutions/07-safety-and-operations/` — SEL design.
