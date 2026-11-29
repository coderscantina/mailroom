# Milestone 08: Tags, rules and release

Built on 2026-11-29 on branch `task/w4-m08`, from `1931cee`. Code is in `ff576d2` (server) and `15cdabf` (web app). Screenshots are in [m08/](m08/). Machine: Apple M1 Pro, 10 cores, 32 GB, macOS 27.2.1, Rust 1.100.0, Bun 1.4.5, Playwright 1.64.1 with Chromium.

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| The fixture expectations for tags pass, and a rule added in the UI tags the next matching message | `crates/mail/tests/corpus.rs` checks the plus-address and `X-Tags` tags of all 50 fixtures, including the 32-tag cap of `x-tags-and-x-inbox`. `crates/store/tests/tags.rs` "rules_tag_the_next_matching_message_in_order": a free-text rule, a rule that sees an earlier rule's tag, no retagging of stored mail, rules kept across a restart. The e2e journey "a rule added in the UI tags the next matching message" adds `subject:invoice` with tags `Billing, invoices` from the inbox menu, first sees `form:shop` refused on the rule, then sends two mails over SMTP: the invoice carries `billing`, the other does not, and the sidebar counts `billing` once. |
| A release to a local test SMTP server delivers the raw message byte for byte, apart from any configured From or subject change | `apps/server/tests/release.rs` "a_release_sends_the_stored_bytes_apart_from_from_and_subject": a second Mailroom's SMTP listener is the relay. The first release stores bytes equal to the sender's stored bytes, a leading-dot line included. The second, with `from` and `subject_prefix`, stores the same bytes with exactly the `From` and `Subject` lines changed. The e2e journey releases through the token server's SMTP, which stores `[e2e] Release me`. |
| A recipient outside the allowlist is refused before connecting to the relay | `apps/server/tests/release.rs` "a_recipient_outside_the_allowlist_is_refused_before_connecting": the relay is a bare `TcpListener`, the answer is 422 `release_blocked` with `details.recipients: ["boss@elsewhere.test"]`, the listener sees no connection and the message has no release record. The release dialog marks the recipient before sending and keeps Send disabled ([release-blocked-dark-1440.png](m08/release-blocked-dark-1440.png)). |
| The relay password never appears in logs, the API or SQLite. A test greps all three | `apps/server/tests/release.rs` "the_relay_password_never_reaches_logs_the_api_or_sqlite": the password comes from a `password_file`, the relay logs in with it (the target stores the mail under the AUTH username), then the test greps every log line at TRACE level, the release answer, `/api/info`, `/api/openapi.json`, the message detail and every file in the data dir after close. None holds the password; the log holds `<redacted>` where the relay's `Debug` was printed. |

## What was built

- **Rules at ingest** (`crates/store/src/tagging.rs`): an inbox's rules run inside the commit's transaction, after the message rows and its plus-address and `X-Tags` tags are written. Each rule is the shared search parser's query compiled by the same SQL compiler lists use, limited to the new row, so a rule matches exactly what a search would. Dates in rules count from the message's arrival in UTC. A rule sees the tags of the rules before it. The 32-tag cap holds across all three sources.
- **Manual tags**: `PATCH /api/messages` takes `add_tags` and `remove_tags` (32 each, normalized). Removing goes first and added tags go to the end. A change that would leave any selected message with more than 32 tags changes nothing and answers `invalid_request` with `field: add_tags`. Tag edits publish `message.updated`.
- **Endpoints** (`apps/server/src/http/tagging.rs`): `GET /api/tags?inbox=`, `GET` and `PUT /api/inboxes/{inbox}/rules` (see [deviations](#deviations-and-open-points)), `POST /api/messages/{id}/release` with `latest`.
- **Release** (`crates/mail/src/release.rs`, `apps/server/src/relay.rs`): the stored bytes with an optional `From` line and subject prefix spliced in, every other byte kept. A missing header is added at the end of the header block; a non-ASCII prefix becomes one RFC 2047 word. The allowlist is case-insensitive globs with `*`, checked before any connection. The envelope sender follows a `From` override, else the original envelope sender, else the `From` header. `lettre` sends it with no TLS, STARTTLS or implicit TLS and PLAIN or LOGIN auth, with a 30 s timeout. Each attempt is recorded on the message with the relay's last reply, published as `message.released`, and a refusal answers 502 `relay_failed` with the reply.
- **Relay config** (`apps/server/src/config.rs`): a `[relay]` table in `config.toml` with `host`, `port` (default by TLS mode), `tls` (`none`, `starttls` default, `implicit`), `auth` (`plain` default, `login`), `username`, `password_file`, `allowed_recipients`, `from` and `subject_prefix`. The password comes from `password_file`, else `MAILROOM_RELAY_PASSWORD`, read once at startup into a type whose `Debug` prints `<redacted>`. A username without a password refuses to start. The existing secret check still refuses `password` in the file. `GET /api/info` shows the relay without the password.
- **Web app**: the sidebar's Tags section under the inboxes, with counts for the current scope, live from `inbox.counts` and `message.updated`; a tag sets `q=tag:<name>`, and the list now follows `?q=` when the route changes it. The tag editor (`t`, the reader's tag action, the bulk bar) shows chips, known tags to pick and sends only the difference. The rules editor (`components/rules/RulesEditor.vue`) loads, reorders and saves the rules as a whole, shows a refused rule's message under it, and lives in `RulesDialog.vue` from the inbox menu. The release dialog defaults to the envelope recipients, marks each recipient against the allowlist, shows the relay's defaults as placeholders and keeps the relay's answer on screen; the reader lists the last three releases under the header, a failed one in red.

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | 135 passed, 0 failed. New: 4 in `crates/mail/src/release.rs`, 1 in `crates/api/src/tagging.rs`, 3 in `crates/store/tests/tags.rs`, 3 in `apps/server/tests/release.rs`, 2 in `apps/server/tests/messages.rs`, plus extended tag-name, config, hub and API round-trip tests |
| `cargo run -p mailroom-server --bin export-types -- --check` | pass, 56 files |
| `bun run typecheck`, `bun run lint` | pass |
| `bun run test` | 18 passed in 8 files, 5 new in `tags.test.ts` and `release.test.ts` |
| `bun run build && bun run e2e` with `MAILROOM_E2E_PORT_OFFSET=400` | 47 passed, 11 new in `e2e/tags.spec.ts`: three journeys, and axe plus no horizontal overflow for the sidebar tags, tag editor, release dialog and rules dialog in dark and light at 1440, 1024, 768 and 390 |

## Changes to shared files

- `crates/api`: a new module `tagging.rs` with `TagCount`, `TagList`, `Rule`, `RuleList`, `ReleaseRequest` and `Release`. Additions to `MessagesPatch` (`add_tags`, `remove_tags`), `MessageDetail` (`releases`) and `RelayInfo` (`allowed_recipients`, `from`, `subject_prefix`). Generated files regenerated.
- Migration `0005_rules_and_releases.sql`: `inbox_rules` and `message_releases`, both start empty. The writer's `purge` deletes a message's releases, and deleting an inbox deletes its rules.
- Locale catalogs: `tags.*`, `rules.*` and `release.*` in English and German.
- `SidebarRow.vue` takes an optional `count` in muted ink. `MailSidebar.vue` mounts `SidebarTags` below the inbox block. `useLiveTopics` in `useMessages.ts` is exported. `ListPane.vue` binds `t` and follows `?q=`. `playwright.config.ts` gives the open server a `[relay]` pointing at the token server.

## Deviations and open points

- **Rules endpoint.** The contract puts `rules` inside `InboxSettings` and `PATCH /api/inboxes/{inbox}`, which milestone 07 owns. To stay out of 07's endpoint, rules have their own `GET` and `PUT /api/inboxes/{inbox}/rules`, with the contract's rules: replaced as a whole, 50 at most, `invalid_query` with `details.rule`. A rule also needs at least one tag (`invalid_request` with `details.rule`). At the wave merge, 07's `PATCH` can call `Store::set_rules` and `Store::rules` for its `rules` key; whether the separate route stays is Mike's call, my recommendation is to keep it, since the editor saves rules on their own.
- **Allowlist default.** With no `allowed_recipients`, a release may go to any address. A relay is only there when someone configured it, and every release is explicit, so this follows Mailpit. If Mike wants an empty allowlist to block everything instead, it is a one-line change in `allowed`.
- **Additions to `RelayInfo`.** The dialog needs the allowlist and the defaults before sending, so `/api/info` shows them. None is a secret.
- **`From` and subject defaults.** `from` and `subject_prefix` in `config.toml` apply when the request names none. The request cannot clear a configured default.

## Not verified

- STARTTLS and implicit TLS to a real relay, and LOGIN auth: the tests use a plain-text relay with PLAIN. The code paths are `lettre`'s own.
- No mail went to a real external relay, per the workflow rule that this needs Mike's go.
- Milestone 07 may require TLS for PLAIN and LOGIN on Mailroom's own SMTP. The password test logs in to a second Mailroom over plain text, so after the merge it may need `--smtp-auth-allow-insecure` or a TLS relay.

## UI surfaces for the rating page

| Surface | Route | `data-demo` selectors | Screenshots |
| --- | --- | --- | --- |
| Sidebar tags | `/inboxes/<inbox>?q=tag:<tag>`; drawer below 1024px (`open-drawer`) | `sidebar-tags`, rows by `data-tag="<name>"` | `sidebar-tags-{dark,light}-{1440,1024,768,390}.png` |
| Tag editor | `/inboxes/<inbox>/messages/<id>`, then `t` or `reader-tags`; `bulk-tags` with a selection | `tag-editor`, `tag-chip`, `tag-input`, `tag-save` | `tag-editor-*.png` |
| Rules dialog | `/inboxes/<inbox>`, `inbox-actions` then `tag-rules` | `rules-dialog`, `rules-editor`, `rule`, `rule-query`, `rule-tags`, `rule-add`, `rules-save` | `rules-*.png` |
| Release dialog | `/inboxes/<inbox>/messages/<id>`, then `reader-release` | `release-dialog`, `release-to`, `release-recipients` (items with `data-allowed`), `release-send`, `release-outcome` | `release-*.png`, `release-blocked-dark-1440.png`, `release-sent-dark-1440.png` |
| Release history | the reader of a released message | `release-history` (items with `data-ok`) | `release-history-dark-1440.png` |

## Follow-ups

- `ReaderFacts.vue`: the copy-code button's visible text renders as "Code482913" (no space between the two spans), so axe's `label-content-name-mismatch` fails against its label "Copy code 482913" on any message with a code. Found while writing this milestone's journeys, not fixed here. The journeys use mail without a code.
- Clicking a sidebar tag closes the open message, like changing folders in a mail client. If the reader should stay, the tag link needs the message in its route.
