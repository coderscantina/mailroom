# Milestone 03: Web shell and API export

Built on 2026-11-29 on branch `task/w2-m03`, in parallel with milestone 02. The store still answers `Unimplemented` for every read, so the journeys answer `/api/info` and `/api/inboxes` in the browser and use the real server for everything else: the web files, the guard, the token prompt and SSE.

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| `export-types --check` passes, and changing a wire type without regenerating fails it | `cargo run -p mailroom-server --bin export-types -- --check` prints "generated types are up to date (29 files)". Renaming a `Health` field on the wire without regenerating made it exit 1 with `changed: Health.ts` and `changed: crates/api/openapi.json` (see [drift check](#drift-check)). `export::tests::drift_names_each_changed_file` covers changed, missing and stale files. |
| The release binary serves the UI with no files next to it, and with brotli for browsers that ask | See [release binary](#release-binary). |
| Sending a message over SMTP updates the sidebar count live without a reload | Verified up to the hub: `tests/http.rs` publishes `inbox.counts` on the hub and reads the frame from `/api/events`, and resumes with `Last-Event-ID`. In the browser, `shell.spec.ts` "a live inbox.counts frame updates the sidebar without a reload" changes the count from one SSE frame with no page load. The full SMTP path is `live.spec.ts`, which skips itself while SMTP answers 421 and runs once milestone 02 merges. |
| A non-loopback bind without a token refuses to start. With a token, the UI asks for it and the API refuses requests without it | `access::tests::a_public_bind_needs_a_token` (HTTP or SMTP on a non-loopback address fails with a message naming `--token-file` and `MAILROOM_TOKEN`). `tests/http.rs` "a_token_guards_the_api..." and `access.spec.ts`: 401 without the token, bearer and HttpOnly cookie accepted, the prompt rejects a wrong token and signs in with the right one. |
| The shell passes axe in dark and light and has no horizontal overflow at the four widths, with screenshots | `shell.spec.ts` runs axe (all rules) and checks `scrollWidth - innerWidth == 0` at 1440, 1024, 768 and 390 in both themes, plus axe on the drawer, the command palette, the help dialog and the token prompt. Screenshots in [m03/](m03/). |

## Release binary

`cargo build --release -p mailroom-server --bin mailroom` after `bun run build` in `apps/web`, then the binary copied alone into an empty temp dir and started there without `--web-dir`:

- The binary is 5.3 MB (macOS arm64, release profile) with the UI inside.
- `GET /` answers `index.html`; `GET /inboxes/shop` (a client route) answers 200 with it.
- `GET /assets/index-Dh3llMMh.js` with `Accept-Encoding: br, gzip` answers `content-encoding: br`, `cache-control: public, max-age=31536000, immutable`, `content-type: text/javascript; charset=utf-8`. With `gzip` only it sends gzip, and with no `Accept-Encoding` the plain 43,041 bytes.
- `serve --http-bind 0.0.0.0:8142` without a token exits 1 with "HTTP binds to 0.0.0.0:8142, which is reachable from other machines, so Mailroom needs an access token. Write one to a file and pass --token-file <path>, or set MAILROOM_TOKEN".

## Drift check

Renaming `Health.status` on the wire with `#[serde(rename = "state")]` and running the check without regenerating:

```
generated types drifted; run export-types and commit the result:
  changed: Health.ts
  changed: crates/api/openapi.json
exit 1
```

After reverting the change the check passes again.

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass (server: 16 unit, 10 HTTP integration; api: 11) |
| `export-types --check` | pass |
| `bun run typecheck`, `bun run lint`, `bun run test` | pass (10 vitest tests, including the en/de parity test) |
| `bun run build && bun run e2e` | 19 passed, 1 skipped (`live.spec.ts`, waits for SMTP from 02) |

## Interfaces

- `crates/api`: `Info`, `SmtpInfo`, `HttpInfo`, `TlsMode`, `RelayInfo`, `Health`, `HealthStatus`, `InboxList`, `SessionRequest`, the event data types in `events.rs` (`InboxRef`, `InboxCounts`, `MessageIds`, `MessageRef`, `MessageReleased`, `Resync`) and `EVENTS`, the name table. `ErrorCode::ALL`. `export` writes `apps/web/src/generated` (ts-rs files, `errors.ts`, `events.ts` with the `LiveEvents` map, `index.ts`) and `crates/api/openapi.json`.
- The `export-types` bin lives in `apps/server/src/bin/` because utoipa-axum declares the paths next to the handlers; `crates/api` cannot depend on the server.
- `hub.rs`: `Topic::Message`, `Topic` parsing, `Event::topics` and `Event::data_for`, a ring per topic (256 events for `inboxes` and `inbox:<name>`, 16 for `message:<id>`, 4,096 topics), `Hub::subscribe_topics` and `Hub::head`. `Event`'s variants and `publish` are unchanged for milestone 02.
- `lib.rs` reads the access rule before anything binds (`http::Access::from_args`). `build.rs` reruns when the web build appears.
- The token comes from `--token-file`, else `MAILROOM_TOKEN`, read in `http/access.rs` because `config.rs` belongs to 02. The session cookie `mailroom_session` holds the token, HttpOnly, SameSite=Strict, 30 days.
- Host rule: `localhost`, `*.localhost` and IP literals always; any name when a token is set, since the token already stops a rebinding page. `Origin`, when sent, must name the same authority as `Host`.

## UI surfaces for the rating page

| Surface | Route | Selector |
| --- | --- | --- |
| Frame and sidebar with live counts | `/inboxes/shop` at 1440 | `[data-demo="sidebar"]` |
| Empty list with search | `/inboxes/shop` | `[data-demo="list"]` |
| Empty reader | `/inboxes/shop` | `[data-demo="reader"]` |
| Pane resizers | `/` at 1440 | `[role="separator"]` |
| Sidebar drawer | `/` at 390, after `[data-demo="open-drawer"]` | `[data-demo="drawer"]` |
| Phone reader step with back | `/inboxes/shop/messages/<id>` at 390 | `[data-demo="back"]` |
| Command palette | `mod+k` or `g i` | `[data-demo="palette"]` |
| Help dialog | `?` | `[role="dialog"]` |
| Appearance menu (theme, accent, density, language) | any | `[data-demo="appearance"]` |
| Token prompt | server with a token | `[data-demo="token-prompt"]` |

## Not verified

- SMTP to sidebar, end to end: verified after the merge with milestone 02 on 2026-11-29. `e2e/live.spec.ts` ran and passed with the other 19 journeys, and `/api/inboxes` answers with real counts.
- `inbox.counts` throttling at 250 ms is the publisher's job (02).
- Ring sizes are a first guess; decision 0007 leaves the memory measurement to 02 and 11.

## For milestones 04 and 05

- `MessageRow`, `RowMarkers`, `ReaderHeader`, `ReaderFacts` and `ReaderActions` are ported from the prototype into `components/mail/` but not rendered yet. `ReaderFacts` takes a small `ReaderFacts` shape to fill from the message detail. The reader subject is an `h2`; the list holds the page's `h1`.
- Routes `/messages/:message` and `/inboxes/:inbox/messages/:message` already drive the phone step; the reader shows "This message is not here" for any id until 04.
- `useLive(topic, { event, reset })` follows a topic on the tab's one stream. `reset` fires on a fresh stream and on `resync`: re-read there.
- The shortcut registry supports sequences (`g i`). Symbol keys match the typed character only, so `?` and `/` do not collide.
- The default sidebar is 264 px, not the prototype's 248, so "Jump to anything Ctrl K" and the SMTP address fit on Windows and Linux.
- The tags section of the sidebar waits for `GET /api/tags` (08).
