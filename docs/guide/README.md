# Mailroom user guide

Mailroom catches the mail your apps send over SMTP, sorts it into inboxes by SMTP username, and lets you, your tests and your agents read it. Each page below stands on its own.

- [Install](install.md): Homebrew, release archives, building from source.
- [Set up your app](app-setup.md): SMTP settings for Laravel, Symfony, Rails, Django, Node, Go and PHP `mail()`, plus TLS and logins.
- [Search language](search.md): the query syntax of the search box, `wait`, `assert` and the MCP tools.
- [Testing](testing.md): wait for a mail, read its code or link and assert on it from Playwright, Vitest, Pest, curl and the command line.
- [MCP](mcp.md): connect Claude Code, Cursor and Codex.
- [Configuration](config.md): every command, flag and `MAILROOM_*` variable, `config.toml`, the relay, the data directory and retention.

The exact HTTP API is in the [API contract](../contracts/api.md), and the OpenAPI document is `crates/api/openapi.json`.

## The five-minute path

```sh
mailroom serve
```

Set your app's SMTP host to `127.0.0.1`, port `1025`, username to the inbox name (for example `shop`). Send a mail, then open <http://127.0.0.1:8025> or fetch its code:

```sh
mailroom wait --inbox shop --since 2m --extract code
```
