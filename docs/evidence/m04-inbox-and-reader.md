# Milestone 04: Inbox and reader

Built on 2026-11-29 on branch `task/w3-m04`, on top of `9a6994c`, in parallel with milestone 05. Screenshots are in [m04/](m04/).

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| Every fixture renders in the reader with no console errors, and no script in an HTML message runs | `reader.spec.ts` "every fixture renders in the reader with no console errors": all 45 fixtures ingested through `POST /api/messages`, each opened in the reader with its HTML frame, Source, Headers and, where present, Attachments tab. No page error and no console error from the app. The sandboxed mail frame logs what its policy blocks (remote images, and the journeys' own init scripts, which Playwright injects into every frame); those are filtered by their `/html` URL and are the sandbox working. "no script in an HTML message runs": a message with `<script>`, an `onerror` handler and a `javascript:` link leaves its probe text unchanged and posts nothing to the app. |
| A search from the 01 table returns the expected messages through the UI | `reader.spec.ts` "a search from the contract table returns the expected messages": typed into the search field over the corpus inbox, `has:attachment`, `subject:reset`, `tag:checkout` and `has:attachment -subject:fwd` show exactly the fixtures their expectations name. `form:alice` (row 34) shows `invalid_query` with `form` marked at position 0, length 4, and sets `aria-invalid`. Server side, `apps/server/tests/messages.rs` checks the same error details over HTTP. |
| New mail appears in the open list within one frame of the SSE event, with no flicker, and the selection stays put | `reader.spec.ts` "new mail appears within one frame of its event": a second reader of the event stream notes when the `message.added` frame arrives, a MutationObserver notes when the row is in the DOM. Measured 1.60 to 1.70 ms in three runs, against 16.7 ms. The open row is the same DOM node before and after, still `aria-current`. The row comes from the frame's own `MessageSummary`, no request in between. When the list is scrolled down, the first visible row keeps its place (scroll anchoring in `ListPane.vue`); this case has no journey. |
| Every action works by keyboard alone. Focus is visible and the help dialog lists the keys | `reader.spec.ts` "every action works from the keyboard": `j`, `k`, `u` twice, `3` and `2` for tabs, `x` twice and `e` to delete two picked messages, `/`, Tab to a visible outline, `?` listing the keys, then `mod+k` "Delete inbox" with the confirmation answered by Tab and Enter. "mark all read and delete all clear an inbox from its menu" covers the inbox menu. |
| Dark and light screenshots at the four widths on the demo data, and axe passes on the list and the reader | `reader.spec.ts` "the list and the reader pass axe without overflow" in both themes at 1440, 1024, 768 and 390: no violations, no horizontal overflow, no console errors, on the demo seed. axe excludes the mail frame, which holds the sender's markup. Screenshots of a clean demo server: `inbox-{dark,light}-{1440,1024,768}.png`, `list-{dark,light}-390.png`, `reader-{dark,light}-390.png`. |

## What was built

- **Endpoints** (`apps/server/src/http/messages.rs`): `GET /api/inboxes/{inbox}/messages`, `GET /api/messages` with `q`, `tz` (IANA or `+01:00`), `limit` and `before`, `POST /api/messages` (415 without `message/rfc822`, 413 over `--max-message-size`, envelope from `?from`/`?to` or the headers), `PATCH /api/messages` (read flag by `ids` or `q`), `DELETE /api/messages` (`?ids=` up to 100, or `?q=` with `inbox`), `GET` and `DELETE /api/messages/{id}`, `/raw`, `/html`, `/parts/{part}`, and `DELETE /api/inboxes/{inbox}`. Every `{id}` takes `latest` with `?inbox=`.
- **Sandbox**: `/html` inlines `cid:` images as `data:` URLs and adds `target="_blank" rel="noopener noreferrer"` to every `<a>`. It is served with `Content-Security-Policy: sandbox allow-popups allow-popups-to-escape-sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:` (plus `https: http:` with `remote=1`), `nosniff` and `Referrer-Policy: no-referrer`. Raw and parts get `sandbox` with no exceptions, so a text/html or SVG part opened in its own tab runs nothing either. The frame has `sandbox="allow-popups allow-popups-to-escape-sandbox"`, no `allow-scripts`, no `allow-same-origin`.
- **Store** (`crates/store/src/detail.rs`, `html.rs`, `mutate.rs`): `Store::detail`, `part`, `html`, `latest`, and `set_read`, `delete`, `delete_inbox` through the writer, which keeps the inbox counters. A delete by query runs in batches of `purge_batch` (500) and stops at the newest rowid it saw first, so mail arriving meanwhile stays.
- **Live**: `message.updated` (or `inbox.changed` past 500 ids) and `message.deleted` on the inbox and `message:<id>` topics, `inbox.deleted`, and throttled `inbox.counts`. The list inserts `message.added` without a query and re-reads its first page with one; it drops deleted ids locally. The reader follows `message:<id>`.
- **List**: day groups, a virtual list (`@tanstack/vue-virtual` 3.13.12) paging by cursor, unread dot and read rows at 70%, ctrl/cmd-click and shift-click to pick, `x` to pick by keyboard, a bulk bar (read, unread, delete), search errors at their position, the inbox menu (mark all read, delete all, delete inbox, the deletes confirmed), the same three in the command palette.
- **Reader**: the settled header, tabs HTML (desktop or phone width, remote images on request), Text, Source (headers and boundaries set apart, first 1 MB), Headers (with the envelope and session), Attachments (download, image previews), Links and codes and Checks disabled. The last tab picked is kept in browser storage. Opening a message marks it read once; `u` can mark it unread again.
- **Demo**: `scripts/demo-seed.ts` (bun) and the Demo section of AGENTS.md. `prototypes/inbox` is deleted.

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | 101 passed. New: `crates/store/tests/reader.rs` (4), `apps/server/tests/messages.rs` (3), unit tests in `html.rs`, `messages.rs`, `message.rs` |
| `export-types --check` | pass, 38 files |
| `bun run typecheck`, `lint`, `test` | pass, 11 tests (new: `source.test.ts`) |
| `bun run build && bun run e2e` | 35 passed (15 new in `reader.spec.ts`) |

## Changes to shared files

- `crates/api/src/lib.rs`: `mod message` and one `pub use`. `export.rs`: four export roots.
- `crates/mail/src/parse.rs`, `lib.rs`: `Mail::part_body` and `PartBody`, a decoded part by its id.
- `crates/store/src/lib.rs`: three module lines and two `pub use`. `writer.rs`: the `mutate` child module, `Job::Mutate` and its match arm. `query.rs`: `SUMMARY_COLUMNS` and `summary` made `pub(crate)`, new `matching` and `with_ids`. `Cargo.toml`: `base64`.
- `apps/server/src/http/mod.rs`: `mod messages` and seven `routes!` lines. `ingest.rs`: `publish_deleted` and `MAX_EVENT_IDS` made `pub(crate)`. `Cargo.toml`: `mailroom-mail`.
- `docs/contracts/api.md`: `MessageDetail` gains `attachments` and a nullable `client_addr`; an `Attachment` row.
- `apps/web/package.json`: `@tanstack/vue-virtual`. `e2e/fixtures.ts` answers message lists with an empty page, so the shell journeys stay independent of mail other journeys send.

## Deviations and open points

- **Read rows**: the settled rule dims the whole read row to 70%. At 70% the muted time and snippet fail WCAG AA in both themes, and axe flags them. The row now dims the sender and subject, in primary ink, and leaves the muted lines as they are. Up to Mike whether design.md should say so.
- `MessageDetail` has no `links`, `codes` or `releases` yet: 05 and 08 own those types.
- `MessagesPatch` takes `read` only; `add_tags` and `remove_tags` are refused as unknown fields until 08.
- The query limits of 50 terms and 8 levels still answer `invalid_query`, from the parser; the 1,000 character limit answers `invalid_request` as the contract says.
- The all-inboxes view follows at most 30 inbox topics. Past that, mail in the other inboxes shows after the next re-read.
- `c`, `l` and `t` are not bound: 05 and 08 own them.

## Not verified

- Live insertion while the list is scrolled down: no journey, and not tried by hand either.
- Paging past the first 50 messages is covered by the HTTP test of `next_cursor`, not by a journey.
- Firefox and Safari: the journeys run Chromium only.
- `POST /api/messages` at the full 25 MB limit.

## UI surfaces for the rating page

| Surface | Route | Selector, action |
| --- | --- | --- |
| List with unread and read rows | `/` | `[data-demo="list"]`, rows `[data-demo^="row"]`, `[data-demo="row-unread"]`, `[data-demo="row-selected"]` |
| Reader header and tabs | `/messages/<id>` | `[data-demo="reader-header"]`, `[data-demo="tabs"]` |
| HTML width toggle, remote images | newsletter `/messages/<id>` | `[data-demo="html-width"]`, `[data-demo="remote-images"]` |
| Source, Headers, Attachments | press `3`, `4`, `5` | `[data-demo="source"]`, `[data-demo="headers"]`, `[data-demo="attachments"]` |
| Bulk bar | cmd/ctrl-click two rows, or `x` | `[data-demo="bulk-bar"]` |
| Search error | type `form:priya` | `[data-demo="search-error"]` |
| Inbox menu and confirmation | `/inboxes/shop`, click the menu | `[data-demo="inbox-actions"]`, `[data-demo="confirm"]` |
| Phone list and reader steps | 390 px, `/` and `/messages/<id>` | `[data-demo="back"]` |

## For milestones 05, 08 and 09

- **05**: add `links` and `codes` to `MessageDetail` (`crates/api/src/message.rs`) and fill `facts.code` and `facts.link` in `ReaderPane.vue` (the `facts` constant); the copy controls in `ReaderFacts.vue` show as soon as either is set. Enable the Links and codes tab in `ReaderTabs.vue` (`available.links`) and add its panel. Bind `c` and `l`. Deleting a message goes through `purge` in `writer.rs`, which must also delete the extraction rows.
- **08**: `MessagesPatch` gets `add_tags` and `remove_tags`; `set_read` in `crates/store/src/mutate.rs` is the pattern. `ReaderHeader` takes `can-release`.
- **09**: `facts.check` in `ReaderPane.vue`, and `available.checks`.
