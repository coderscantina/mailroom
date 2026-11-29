<div align="center">

<img src="docs/assets/logo.svg" alt="" width="72" height="72">

# Mailroom

**Catch the mail your apps send, and let your tests and agents read it.**

A local mail-testing server for developers and coding agents. One binary with the web UI built in, no Docker, no database to run.

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![CI](https://github.com/coderscantina/mailroom/actions/workflows/ci.yml/badge.svg)](https://github.com/coderscantina/mailroom/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/coderscantina/mailroom)](https://github.com/coderscantina/mailroom/releases)

[Install](#install) · [Quick start](#quick-start) · [Guide](docs/guide/README.md) · [Testing guide](docs/guide/testing.md) · [Changelog](CHANGELOG.md)

<img src="docs/assets/demo.gif" alt="An app sends a sign-in mail, mailroom wait prints the code, and an agent reads it over MCP while the mail shows up in the UI" width="860">

<img src="docs/assets/screenshot-inbox.png" alt="The Mailroom inbox with a sign-in code mail open, its code and sign-in link shown above the message" width="860">

</div>

## What it does

Point your app's SMTP settings at Mailroom. Every message it sends lands in Mailroom instead of a real inbox, where you read it in the browser and your tests and agents read it over HTTP or MCP.

- **Project inboxes.** The SMTP username picks the inbox, so several apps share one instance and never see each other's mail. An inbox is created by its first message.
- **Wait and assert.** `GET /api/wait` holds the request until the next matching mail arrives. `POST /api/assert` checks an expectation and says why it failed.
- **Links and codes.** Every message has its links and one-time codes pulled out, so a test gets the sign-in code or the reset link in one call.
- **For coding agents.** An MCP server at `/mcp`, and `mailroom mcp` as a stdio bridge, with the same tools as the API.
- **A fast, keyboard-first UI.** Live updates, full-text search with a small query language, and a reader with HTML, text, source, headers, attachments, links and codes.
- **Checks.** An HTML check scored against the [caniemail](https://www.caniemail.com/) data, and a link check on request.
- **SMTP the way your app speaks it.** ESMTP with AUTH, STARTTLS and implicit TLS, size and recipient limits, and per-inbox chaos that injects SMTP errors so you can test retries.
- **A CLI.** Sendmail mode for PHP's `mail()` and cron, plus `wait`, `list`, `ingest` and `export`.
- **Local by default.** It listens on `127.0.0.1`, and any other address needs an access token. Mail leaves only when you release a message to a real relay.

Mailroom does Mailpit's job in its own way. It is not API-compatible with Mailpit.

## Screenshots

<img src="docs/assets/screenshot-links-codes.png" alt="The Links and codes tab of a message, listing its one-time code and sign-in link" width="860">

<img src="docs/assets/screenshot-checks.png" alt="The Checks tab of a newsletter, listing HTML features that email clients do not support" width="860">

<img src="docs/assets/screenshot-empty-inbox.png" alt="An empty inbox with the SMTP host, port and username to use and a Laravel config snippet" width="860">

## Install

### Homebrew (macOS and Linux)

```bash
brew install coderscantina/tap/mailroom
brew services start mailroom   # or run `mailroom serve` in a terminal
```

### Release archives

Download the archive for your platform from the [latest release](https://github.com/coderscantina/mailroom/releases/latest): macOS arm64 and x64 (signed and notarized), Linux x64 and arm64 (static, any distribution) and Windows x64. Each has a `.sha256` file next to it.

```bash
tar -xzf mailroom-<version>-<target>.tar.gz
sudo mv mailroom-<version>-<target>/mailroom /usr/local/bin/
mailroom --version
```

## Quick start

Start the server:

```bash
mailroom serve
```

SMTP listens on `127.0.0.1:1025` and the UI on <http://127.0.0.1:8025>. These are the ports Mailpit uses, so stop Mailpit first or pick others with `--smtp-bind` and `--http-bind`.

Point your app at SMTP host `127.0.0.1`, port `1025`, with the inbox name as the username, for example `shop`. Any password works. Then send a mail from your app, or from the shell:

```bash
printf 'From: app@example.com\r\nTo: ada@example.com\r\nSubject: Your code\r\n\r\nYour code is 424242.\r\n' |
  curl -sS smtp://127.0.0.1:1025 --user shop:any --mail-from app@example.com --mail-rcpt ada@example.com --upload-file -
```

Open <http://127.0.0.1:8025> to read it, or let a test fetch the code:

```bash
curl -s "http://127.0.0.1:8025/api/wait?inbox=shop&since=2m&extract=code" | jq -r .code
```

The [testing guide](docs/guide/testing.md) shows the same with Playwright, Vitest and Pest.

Settings come from flags, `MAILROOM_*` environment variables and `~/.config/mailroom/config.toml`. The [config reference](docs/guide/config.md) lists every flag, variable and setting.

## Tech stack

- **Server:** Rust with Axum and SQLite with FTS5, raw messages stored compressed
- **Web app:** Vue 3, Vite and Tailwind 4, built with Bun and embedded in the binary
- **API:** a REST API with an OpenAPI document in [`crates/api/openapi.json`](crates/api/openapi.json), generated from the Rust types

## Contributing

Bug reports and pull requests are welcome. Start with the [contributing guide](CONTRIBUTING.md). It covers the dev setup, the gitmoji commit format and the checks CI runs.

Please report vulnerabilities privately, as described in the [security policy](SECURITY.md).

## License

Mailroom is licensed under the [MIT license](LICENSE), copyright Coder's Cantina.

## Acknowledgements

- Ralph Slooten and contributors for [Mailpit](https://github.com/axllent/mailpit), whose features Mailroom learned from
- Rémi Parmentier and contributors for [caniemail](https://github.com/hteumeuleu/caniemail), the data behind the HTML check
