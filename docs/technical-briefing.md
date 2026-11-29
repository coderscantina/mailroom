# Technical briefing

Revision 1, agreed with Mike on 2026-11-28. Nothing described here is built or measured yet.

## Product contract

**Audience.** Developers who test the mail their apps send, on their own machine or in CI, and the coding agents working alongside them. One person runs one instance. Several projects share it.

**Runtime shape.** One binary, `mailroom`. `mailroom serve` runs the SMTP listener, the HTTP server with the embedded UI, the REST API, live events and MCP in one process with one data directory. The other subcommands are clients of a running server, except `ingest` and `export`, which also work offline against a data dir.

**First release includes:**

- SMTP capture: ESMTP with SIZE, 8BITMIME, SMTPUTF8 and PIPELINING. Optional AUTH (PLAIN, LOGIN, CRAM-MD5) and STARTTLS or implicit TLS. A message size limit and a recipient limit.
- Project inboxes, routed by SMTP username and created on first use ([0004](decisions/0004-inbox-routing.md), [mail model](contracts/mail-model.md#inbox-routing)).
- Per-inbox chaos: inject SMTP errors on MAIL FROM, RCPT TO or AUTH with a code and a probability, so apps can test retries.
- A three-pane web UI. Panes: inboxes and tags, a message list, and a reader with HTML, text, source, headers, attachments, links and codes, HTML check and link check. Keyboard first, live updates, full-text search with a query language ([design](design.md), [API](contracts/api.md#search-language)).
- Link and one-time code extraction for every message ([mail model](contracts/mail-model.md#extraction)).
- Tags from plus-addresses, an `X-Tags` header and per-inbox rules.
- Release: send a captured message on to a real SMTP relay.
- HTML check scored against the caniemail dataset, and a link check with HEAD requests.
- A wait and assert API. A long poll waits for the next message that matches a query, and assertions return pass or fail with the reason ([API](contracts/api.md#wait-and-assert)).
- MCP over streamable HTTP at `/mcp`, and `mailroom mcp` as a stdio bridge ([0006](decisions/0006-mcp.md)).
- CLI: `serve`, sendmail mode (invoked as `sendmail` or `mailroom sendmail`), `wait`, `list`, `ingest` (.eml files, folders and mbox), `export` (an inbox as mbox or a folder of .eml).
- A resource REST API with an OpenAPI document generated from the Rust types and checked for drift in CI ([0002](decisions/0002-rest-api.md)).
- Settings: flags, `MAILROOM_*` env, and `~/.config/mailroom/config.toml`. Per-inbox settings (retention, chaos, tag rules) are edited in the UI and stored in SQLite.
- English and German UI.

**Out of scope for the first release:**

- Mailpit compatibility: its `/api/v1`, websocket, webhook body, `MP_*` env vars and database import.
- A Docker image and crates.io publishing.
- Test helper packages for TypeScript, PHP or Rust. The OpenAPI document is the interface.
- Spam checks (SpamAssassin, Rspamd), POP3, webhooks and Prometheus metrics.
- Server-side screenshots and rendering previews across mail clients.
- User accounts, roles and multi-user access. UI preferences live in the browser.
- Automatic forwarding of every message to a relay. Release is always explicit.

## Architecture

**Stack.** Copied from the sibling workspaces. Versions checked on crates.io on 2026-11-29 ([evidence](evidence/m01/t3-api.md)) and pinned in milestone 02:

- Rust edition 2024, Cargo workspace (resolver 3) with `apps/server` and `crates/*`. `rust-toolchain.toml` pins Rust 1.98 or newer, the floor that `mail-parser` 1.0 sets.
- Runtime and HTTP: tokio 1.54, axum 0.8.9, tower-http 0.7 (compression, limit, timeout, trace), clap 4.6 with derive and env, tracing 0.1, serde 1.
- Storage: sqlx 0.9 with `sqlite-bundled`, `runtime-tokio`, `migrate` and `macros`. It bundles SQLite 3.54.1 through libsqlite3-sys 0.40, which compiles FTS5 in. `zstd` 0.14 for raw messages, `ulid` 3.0 for ids, `directories` 6.0 for the data dir.
- Time: `jiff` 1.0 for timestamps, zones and DST in search dates. It reads the system zone database, so the binary carries none outside Windows. ts-rs and utoipa only know jiff 0.2, so `crates/api` wraps timestamps in one `Timestamp` newtype with its own schema.
- Mail: `mail-parser` 1.0 for MIME, `html2text` 0.17 for HTML as text (search, `body_contains`, MCP bodies), `lettre` 0.11 with `smtp-transport`, `tokio1-rustls` and `builder` for release and the workload senders. SMTP is a hand-written state machine on tokio: the server crates are stale (`mailin` last released in 2024, `samotop` in 2022) and none fit commit-before-250, streaming DATA and chaos.
- TLS: `rustls` 0.23 with the `ring` provider, `tokio-rustls` 0.26, and `rcgen` 0.14 for the self-signed certificate made on first start.
- Web build: `rust-embed` 8.14, with brotli and gzip precompressed at build time ([0001](decisions/0001-single-binary.md)).
- Types: `ts-rs` 12 for the TypeScript types the UI uses, and `utoipa` 6 with `utoipa-axum` 0.3 for the OpenAPI document ([0002](decisions/0002-rest-api.md)).
- MCP: `rmcp` 3.12, the official SDK, with `server`, `macros` and `transport-streamable-http-server`. Its `StreamableHttpService` is a tower service that mounts at `/mcp` in the axum router. `schemars` 1.2 derives the tool input schemas. Milestone 06 confirms it ([0006](decisions/0006-mcp.md)).
- Milestone 02 confirms each crate by measurement against the targets.
- Web: Vue 3.5, vue-router, TanStack Vue Query as the only server cache, vueuse, Kit components on reka-ui, Tailwind 4, lucide icons through Iconify, vue-i18n, Vite, bun, vitest, Playwright with axe-core, and oxlint.

**Process model.** One tokio runtime. The SMTP listener streams each message into a bounded ingest queue. One writer task owns SQLite writes and batches them in short transactions. Reads go through a small read pool. A broadcast hub wakes SSE streams, waits and MCP sessions. A retention task runs after writes and on a timer.

**Crates** (the owners are in the [workflow](development-workflow.md#roles-and-module-ownership)):

| Crate | Holds |
| --- | --- |
| `apps/server` | `mailroom` binary: CLI, config, HTTP router, SSE, MCP, startup |
| `crates/api` | Wire types, the OpenAPI document, TS export, the `export-types` bin |
| `crates/smtp` | SMTP session state machine, AUTH, TLS, chaos, size limits |
| `crates/mail` | MIME parsing, summary, extraction, tag rules, HTML check, link check |
| `crates/store` | SQLite schema and migrations, writer, FTS, retention, disk guard |
| `crates/workload` | Generated mail for capacity tests and demo seeding |

**Template patterns:**

| Pattern | Source | How Mailroom applies it |
| --- | --- | --- |
| Workspace layout, profiles, `build.rs` version and git sha | V1Per `Cargo.toml`, Holocron `apps/server/build.rs` | Same shape, with the probe parts removed |
| Wire types exported to TS with a drift check | Holocron `crates/protocol` | Resource REST in place of the operation registry ([0002](decisions/0002-rest-api.md)). Same byte-stable export and `--check` |
| SSE with topics and resume cursors | V1Per `events.rs`, `crates/protocol/src/live.rs`, web `api/live.ts` | Topics per inbox and per message. Events say what changed and the client re-reads ([0007](decisions/0007-live-events.md)) |
| SPA serving | Holocron and V1Per `http/web.rs` | Assets embedded and precompressed. `--web-dir` overrides for Vite work ([0001](decisions/0001-single-binary.md)) |
| Kit UI, tokens, shell, shortcuts registry, command palette | Holocron `apps/web/src/components/ui`, `assets/css/app.css`, `lib/shortcuts.ts` | Three-pane mail layout inside the same frame and canvas |
| Disk reserve guard | V1Per `crates/storage` | Ingest returns SMTP 452 below the reserve |
| `dev-clock` feature | Holocron and V1Per | Retention, wait timeouts and day grouping in tests |
| Demo seed and screenshot scripts | V1Per `scripts/demo-seed.ts`, `demo-shots.ts` | Seed sends realistic mail over SMTP to three inboxes |
| CalVer `release.sh`, CI, release workflow | V1Per `scripts/release.sh`, `.github/workflows` | Binaries and Homebrew in place of container images ([0008](decisions/0008-distribution.md)) |

## Data and compatibility

- **Storage.** One SQLite database in the data dir, in WAL mode. Message metadata, address and search text go in an FTS5 index. Raw messages are compressed with zstd in a separate table, and parsed parts are derived on read ([0003](decisions/0003-storage.md)).
- **Data dir.** The default is the per-user data dir from the `directories` crate (`~/Library/Application Support/mailroom` on macOS, `$XDG_DATA_HOME/mailroom` on Linux, `%APPDATA%\mailroom` on Windows). Set it with `--data-dir` or `MAILROOM_DATA_DIR`.
- **Retention.** Each inbox keeps at most 1,000 messages and 7 days of mail by default. Both caps can be set per inbox, and the oldest messages go first ([mail model](contracts/mail-model.md#retention)).
- **Upgrades.** Migrations run on start. A database from a newer Mailroom is refused with a clear message.
- **Compatibility.** No Mailpit API, env or data compatibility. The familiar ports stay: SMTP 1025 and HTTP 8025.
- **Stable interfaces from the first release.** `/api` resources as the OpenAPI document describes them, the SSE event names, the MCP tool names, the CLI flags and `MAILROOM_*` env vars. A breaking change after the first release needs a decision record.

## Security and privacy

- SMTP and HTTP bind to `127.0.0.1` by default. Binding to any other address needs a token (`--token-file` or `MAILROOM_TOKEN`). Startup refuses a non-loopback bind without one. With a token set, the API, SSE, MCP and UI accept it as a bearer header or a session cookie set by a token prompt ([0005](decisions/0005-network-exposure.md)).
- SMTP AUTH is optional. With no auth file, any username and password is accepted, and the username only names the inbox. With an auth file, unknown credentials are refused. PLAIN and LOGIN need TLS unless `--smtp-auth-allow-insecure` is set.
- SMTP TLS is off by default, so a client that tries STARTTLS when it is offered never meets a certificate it does not trust. `--smtp-tls starttls` or `--smtp-tls implicit` turns it on, with the certificate from `--smtp-tls-cert` and `--smtp-tls-key`. Without the two, a self-signed certificate is made in `<data dir>/tls` on first use, its key readable by the owner only. The auth file and the key are named by a path in a flag, a `MAILROOM_*` variable or `config.toml`. Their contents are never logged and never returned by the API.
- Captured mail leaves the machine only through a release that someone triggers. Link check sends HEAD requests to the links in a message only when the user runs it, never on ingest.
- The HTML view is a sandboxed iframe with no scripts. Remote images are off until the user loads them for that message.
- Relay passwords and the token come from env or a file path only. They are never read from `config.toml`, never written to SQLite, never logged and never returned by the API.
- Fixtures in the repo are synthetic. Real captured mail, relay credentials and Mike's mail stay out of Git.
- The HTTP server checks the `Host` and `Origin` headers against the bind address to block DNS rebinding from a browser tab.

## Targets

The release gate, measured with a release build on the reference machine: an Apple M1 Pro with 10 cores, 32 GB RAM and macOS 27. The workload comes from `crates/workload`: 50 KB messages with a mix of HTML, text and attachments.

| Measure | Target |
| --- | --- |
| Idle RSS, empty data dir | under 20 MiB |
| RSS while 20 concurrent senders push 50 KB mails | under 60 MiB |
| Sustained ingest, acknowledged after commit, with the UI, SSE and MCP clients connected | at least 750 messages per second |
| Inbox list and FTS search at 100k stored messages | p95 under 50 ms |
| Wait API: SMTP acknowledgement to wait response | p95 under 20 ms |
| Release binary size (macOS arm64) | under 25 MB |
| Cold start to accepting SMTP and HTTP | under 100 ms |

All targets are agreed; Mike adopted the wait latency target on 2026-11-29. On 2026-11-29, after milestone 11 measured 782 to 816 msgs/s, Mike relaxed sustained ingest from 1,000 to 750 messages per second for the first release, and settled that memory targets are in MiB. The targets hold on the reference machine only. Linux numbers are reported without a gate: in an arm64 VM the static musl build with mimalloc ingests 508 to 563 msgs/s with everything connected (Mike, 2026-11-29); a bare-metal Linux run follows the first release. Milestone 02 measures the storage and ingest part early. Milestone 11 repeats the full set with the UI, SSE and MCP clients connected.

## Release

- License MIT, copyright Coder's Cantina. The repo is `coderscantina/mailroom` with the Coder's Cantina community file set (README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, CHANGELOG, `.github` templates).
- Versioning is CalVer `YY.M.D` with V1Per's `release.sh`. A tag `vYY.M.D-<sha>` triggers the release workflow.
- Distribution: GitHub release archives for macOS arm64 and x64 (signed and notarized), Linux x64 and arm64, and Windows x64. The Homebrew formula goes to Mike's `homebrew-tap` ([0008](decisions/0008-distribution.md)).
