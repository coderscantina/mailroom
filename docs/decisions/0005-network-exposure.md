# 0005: Localhost by default, a token for any other bind

Status: Adopted by Mike on 2026-11-28.

## Problem

Captured mail often holds real names, addresses, reset links and codes. Mailpit binds to all interfaces with no auth by default, which exposes them on any shared network.

## Constraints

- Zero friction for the common case: one developer, one machine, tests and agents on localhost.
- Some setups need a non-loopback bind (VMs, a phone on the LAN to check rendering).
- Relay credentials must never end up in a repo.

## Choice

- SMTP and HTTP bind to `127.0.0.1` by default, with no auth.
- Any other bind address needs a token, from `--token-file` or `MAILROOM_TOKEN`. Without one, startup fails with a message that says how to set it.
- With a token, the API, SSE and MCP take `Authorization: Bearer`. The UI shows a token prompt that sets an HttpOnly session cookie.
- The HTTP server checks `Host` and `Origin` against the bind address and the allowed hosts, to block DNS rebinding from a browser tab.
- The token is at least 16 characters, from any source. Startup refuses a shorter one. Wrong tokens are not throttled. (Mike, 2026-11-29)
- The HTTP server refuses requests that carry `Sec-Fetch-Site: cross-site` on `/api/*` and `/mcp`, which covers the raw, html and part routes. The UI routes stay frameable, so IDE preview panes work. (Mike, 2026-11-29)
- `--allow-host <name>` (env `MAILROOM_ALLOW_HOST`, `allow_host` in `config.toml`) names the host names a reverse proxy forwards. The `Host` and `Origin` checks accept them with any port. Naming one makes Mailroom reachable beyond the machine, so it needs a token, like a non-loopback bind. (Mike, 2026-11-29)
- Mail leaves only through an explicit release. Link check runs only on request.
- Secrets (the token and the relay password) come from env or a file path, never from `config.toml` or SQLite, and are never logged or returned.

## Rejected alternatives

- A token always, even on localhost: friction for every test and agent, for little gain on a single-user machine.
- An open bind with optional auth, as Mailpit does: it exposes mail on cafe Wi-Fi.

## Consequences

- CI containers that reach Mailroom from another network namespace need a token. The docs show the two-line setup.
- SMTP AUTH stays separate from the HTTP token. It names inboxes and tests app config.

## Affected contracts

[Technical briefing](../technical-briefing.md#security-and-privacy), [API contract](../contracts/api.md#conventions), milestones [03](../milestones/03-web-shell-and-api-export.md) and [07](../milestones/07-smtp-auth-tls-and-chaos.md).
