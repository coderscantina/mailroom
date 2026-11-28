# Milestone 01, task 3: API contract and crates

Checked on 2026-11-29 on branch `task/01-t3-api`. Docs only, no code exists yet. Feeds the milestone report `docs/evidence/m01-contracts-fixtures-and-sources.md`.

## Settled

All in the [API contract](../../contracts/api.md). It has no "settle in 01" marker left.

- **Conventions**: error codes with HTTP status (15 codes), request limits, the `tz` parameter, inbox name normalization in paths, `latest` on every message path, dotted MIME part paths.
- **Resources**: the final route table with request and response types, field-level shapes, and `POST`/`DELETE /api/session` for the UI token prompt that [0005](../../decisions/0005-network-exposure.md) needs but the old table lacked. `DELETE /api/messages` takes its selection in the query string, since many clients and OpenAPI generators drop DELETE bodies.
- **Search language**: EBNF grammar, precedence (`-`, then `OR`, then AND, as in Gmail), escaping, case rules, date, time, duration, keyword and size forms, timezone and DST rules, the mapping of each term to FTS5 or SQL, and a 45-row test table, 13 of them error cases with position and length.
- **Wait**: parameters, `since` forms (now, id, time, duration lookback, `0`), `extract` as a filter for messages with a primary code or link, `WaitResult` with `code` and `link` always at the top level, subscribe-then-check ordering.
- **Assert**: six expect forms (`"none"`, `{count}`, `"has_code"`, `{has_link_kind}`, `{subject_contains}`, `{body_contains}`), an optional `within` window, and the reason format.
- **Live events**: 11 event names, their topics, payloads and the endpoints that send them, `<boot>:<seq>` event ids and resume rules.
- **MCP**: eight tool names (unchanged from the draft), parameters, return shapes, verbatim descriptions, error results as `isError`, and body caps: 16,000 characters per body by default, 100,000 max, HTML to text rules, and the truncation marker.

## Crates

Versions and release dates from the crates.io API, 2026-11-29. "Last release" is the newest published version.

| Crate | Version | Last release | Status and notes |
| --- | --- | --- | --- |
| tokio | 1.54.1 | 2026-10-21 | Active |
| axum | 0.8.9 | 2026-04-14 | Active, still on 0.8 |
| tower-http | 0.7.1 | 2026-08-31 | Active, tower 0.5 and http 1 like axum 0.8 |
| sqlx | 0.9.1 | 2026-11-18 | Active. MSRV 1.94. Feature `sqlite-bundled` (plain `sqlite` also turns on load-extension and others) |
| libsqlite3-sys | 0.40.0 | 2026-11-11 | Bundles SQLite 3.54.1. Its `build.rs` passes `-DSQLITE_ENABLE_FTS5` for the bundled build. sqlx-sqlite 0.9.1 accepts `>=0.30.1, <0.41` |
| mail-parser | 1.0.2 | 2026-11-23 | Active (Stalwart). 1.0.0 came out on 2026-10-24 and raised the MSRV to 1.98 |
| mail-builder | 2.0.1 | 2026-11-02 | Active, but not needed: lettre covers building and sending |
| lettre | 0.11.24 | 2026-11-17 | Active. `send_raw` sends stored bytes unchanged for release |
| rustls | 0.23.46 | 2026-11-12 | Active |
| tokio-rustls | 0.26.6 | 2026-09-28 | Active, rustls 0.23 |
| rcgen | 0.14.10 | 2026-08-28 | Active, `ring` or `aws-lc-rs` backend |
| rust-embed | 8.14.0 | 2026-11-11 | Active. Repository moved off GitHub to pyrossh.dev |
| utoipa | 6.0.0 | 2026-09-22 | Active, new major. Has `ulid` and `jiff_0_2` features |
| utoipa-axum | 0.3.0 | 2026-09-22 | Requires axum ^0.8.4 and utoipa ^6 |
| ts-rs | 12.0.1 | 2026-01-31 | Maintained, ten months without a release. `jiff-impl` is for jiff 0.2 |
| schemars | 1.2.3 | 2026-10-12 | Active. Needed for rmcp tool schemas only |
| zstd | 0.14.5 | 2026-11-24 | Active |
| ulid | 3.0.0 | 2026-07-16 | Active |
| clap | 4.6.10 | 2026-11-24 | Active |
| directories | 6.0.0 | 2025-01-12 | Stable, small and done. No newer release needed |
| jiff | 1.0.3 | 2026-11-24 | Active (BurntSushi). Picked over chrono because chrono-tz last released on 2025-07-11 and embeds the zone database |
| html2text | 0.17.4 | 2026-10-18 | Active |
| rmcp | 3.12.0 | 2026-11-26 | Active, official SDK. See below |
| mailin, mailin-embedded | 0.6.5, 0.8.3 | 2024-08-31 | Stale, about 29,000 downloads in 90 days |
| samotop | 0.13.2 | 2022-01-30 | Abandoned |
| smtp-server (kannader) | 0.1.0 | 2022-10-09 | Abandoned |

rmcp 3.12 checked in its source:

- Feature `transport-streamable-http-server` provides `StreamableHttpService`, a tower `Service` over `http::Request`, so it nests into the axum router at `/mcp`.
- It speaks MCP `2026-07-28`, which drops sessions (SEP-2567). Older clients get legacy session mode when `legacy_session_mode` is on.
- `StreamableHttpServerConfig::allowed_hosts` defaults to loopback hosts only, as a DNS rebinding guard. Milestone 06 must set it from the same allowed-host list as the HTTP server ([0005](../../decisions/0005-network-exposure.md)), or non-loopback binds with a token fail at `/mcp`.
- `json_response` serves plain JSON for simple tool calls and falls back to SSE when the handler sends notifications.
- Tool results carry `structured_content`, which the contract uses.

No result changed a settled plan, so there is no decision 0010.

## Not verified

- No crate was compiled. The local toolchain is Rust 1.92, below the 1.94 and 1.98 floors, so a `cargo check` of the set needs a toolchain update first. Milestone 02 pins and builds it.
- Release dates come from crates.io metadata, not the repositories' issue activity.
- The search mapping is written, not run. The test table is the check for 02.

## Open questions

- **Send, then wait.** `since=now` stays the default, as the draft said. A test that triggers the mail before it calls wait misses it. The mitigation is the new duration form (`since=2m`) and the descriptions that point at it. A different default would also match stale mail from an earlier attempt, so I kept it.
- **`408` for a wait timeout.** Kept from the draft. Some HTTP stacks retry a 408 on a reused connection. No known test client does, and `curl -f` fails on it as a script wants. Revisit if a client misbehaves.
- **Requests for the mail model owner**: the summary needs `has_html` (for `has:html`); parts need a stable id, settled here as the dotted MIME path; the FTS index needs a `headers` column and separate `from`, `to`, `cc`, `bcc` columns in place of one `addresses` column; and a release record has no "who" without user accounts, so the API exposes time, recipients, overrides and the relay reply only.
