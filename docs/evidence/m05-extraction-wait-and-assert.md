# Milestone 05: Extraction, wait and assert

Built on 2026-11-29 on branch `task/w3-m05`, from `9a6994c`, with `main` merged twice: once for milestone 04's reader, once for SIGTERM shutdown and the trace header change to the search index. Screenshots are in [m05/](m05/).

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| Extraction matches the corpus expectations for every fixture, with precision and recall reported for codes | `crates/mail/tests/corpus.rs` "every_fixture_parses_to_its_expectation": all 50 fixtures match their links, codes and counts. "code_precision_and_recall": 11 codes found, 11 expected, 11 correct, precision 1.00, recall 1.00. `apps/server/tests/smtp.rs` sends the same 50 over SMTP and compares the stored summaries, counts included. |
| A wait started before the send returns that message, and a wait started after an older match does not return it | `apps/server/tests/wait.rs` "a_wait_started_before_the_send_returns_that_message_with_its_code" and "a_wait_after_an_older_match_ignores_it_unless_since_reaches_back". The e2e journey "links and codes show in their tab" covers the UI side. |
| The wait p95 from SMTP acknowledgement to response is measured and reported | 0.45 to 0.52 ms over 1,000 waits, against the adopted target of 20 ms. See [wait latency](#wait-latency). |
| An assert failure reason names what was expected and what was found | `apps/server/tests/wait.rs` "assert_reasons_name_what_was_expected_and_what_was_found" checks every expect form against the contract's wording. By hand on the release build: `expected no message in inbox "shop" within 1s, found 1 (01M8KCR4NNCHFHWYCP5P1Q5Z8Q)`. |

## What was built

- **Extraction at ingest** (`crates/mail/src/extract.rs`): links from HTML anchors, URLs in the text lines and `List-Unsubscribe`, with kind and primary. Codes from the text body, the HTML body and the subject, with the candidate, drop, context and confidence rules of the [mail model](../contracts/mail-model.md#codes).
- **Code gaps closed** (Mike's decision of 2026-11-29): the subject is the third source of codes. Lowercase codes such as `a7k2q9` are candidates when they hold a digit, and count only with `high` confidence from a context word on their own line. Letters alone never count. Context words add Spanish `código` and Italian `codice` (French uses `code`). Exclusion words and month names now cover French, Spanish and Italian, and `postal` joins the exclusions.
- **Storage** (`crates/store/migrations/0003_extraction.sql`): one `message_extract` row per message with links or codes, the primary link and code in their own columns. The writer's `purge` deletes these rows with the other side tables, so the migration needs no trigger.
- **Endpoints** (`apps/server/src/http/extract.rs`, `apps/server/src/wait.rs`): `GET /api/messages/{id}/links` (`?kind=`) and `/codes`, both with `latest`; `GET /api/wait` with `since`, `count`, `extract` and `timeout` on the live hub, no polling; `POST /api/assert` with every expect form. `MessageDetail` carries `links` and `codes`.
- **Reader**: the header's copy controls show the primary code and link (`ReaderPane.vue`, `ReaderFacts.vue`). The Links and codes tab (`LinksAndCodesTab.vue`) lists codes, then links in document order, each with its kind or "Code", a "Primary" marker, the confidence for codes, a copy button and an open button for links. The tab is disabled for a message with neither. `c` and `l` copy the primary code and link and show the check on the header control. Both are in the help dialog while a message with a code or link is open.
- **Search**: `has:link` and `has:code` read the real counts.
- **Guide**: [docs/guide/testing.md](../guide/testing.md), with curl, Playwright, Vitest and Pest.

## Wait latency

Release build, `target/release/mailroom serve` on a fresh data dir, on the reference machine (Apple M1 Pro, 10 cores, 32 GB, macOS 27.2.1). A scratch Bun script, deleted afterwards, kept one SMTP session open and ran 1,000 rounds: start `GET /api/wait?inbox=…&since=<previous id>&extract=code`, wait 5 ms so the request is held, send one message with a code, note the time of the `250` after DATA, then the time the wait's JSON body was read. Every wait returned the code of the message just sent. No response arrived before its acknowledgement.

| Run | p50 | p95 | p99 | max |
| --- | --- | --- | --- | --- |
| Small HTML mail | 0.33 ms | 0.45 ms | 0.61 ms | 1.65 ms |
| Small HTML mail, second run | 0.33 ms | 0.52 ms | 0.74 ms | 1.93 ms |
| 50 KB HTML mail in 85-byte lines | 0.31 ms | 0.46 ms | 0.70 ms | 1.93 ms |

The server commits before it acknowledges, and the hub event goes out on commit. So most of the measured time is the client reading its own sockets, and the number says little about the server beyond "far below 20 ms". With no UI, SSE or MCP clients connected; milestone 11 repeats it with them.

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | 122 passed. New in this milestone: `crates/store/tests/extract.rs` (2), `apps/server/tests/wait.rs` (6), unit tests in `extract.rs` (6) and `wait.rs` (3) |
| `export-types -- --check` | pass, 50 files |
| `bun run typecheck`, `lint`, `test` | pass, 13 tests (new: `extracted.test.ts`) |
| `bun run build && bun run e2e` | 36 passed (new: "links and codes show in their tab, and c and l copy the primary ones") |

## Changes to shared files

- `docs/contracts/mail-model.md`: codes read the subject, the lowercase candidate and its rule, the French, Spanish and Italian keyword lists, and the shorter known limits.
- `fixtures/mail`: five fixtures, `code-in-subject-only`, `otp-fr`, `otp-es`, `otp-it` and `lowercase-code`, listed in the [corpus report](m01/t2-corpus.md). The corpus count in `crates/mail/tests/corpus.rs` and `apps/server/tests/smtp.rs` is now 50.
- `crates/api/src/message.rs`: `MessageDetail.links` and `codes`. `crates/store/src/detail.rs` reads them with one join.
- `apps/web/src/i18n/{en,de}.json`: an `extract` group, `shortcuts.copyCode` and `copyLink`. `reader.linkKind` is replaced by `extract.linkKinds`, so the header says "Reset link" in English and "Link zum Zurücksetzen" in German instead of the raw kind.
- `docs/milestones/README.md`: the code gap line is gone from Known gaps.

## Deviations and open points

- The previous agent's `useLinksAndCodes.ts` fetched `/links` and `/codes` per message. Since `MessageDetail` now carries both, the reader reads them from the detail and the composable and the two client methods are gone. `primaryFacts` and the tab component are kept.
- "Next to a code keyword" for lowercase codes is read as the `high` distance: a context word on the same line with at most three words between. "Your code is a7k2q9" counts. A lowercase code on the line under "Your code" does not.
- Link kind keywords are still English and German. Mike's decision named code extraction, so French, Spanish and Italian anchor texts such as "Réinitialiser" fall back to the URL keywords or `other`.
- The link copy control in the header lost its `aria-label` "Copy link": axe flagged it (`label-content-name-mismatch`) once a real link showed. It now has a hidden "Copy link" before the visible text.

## Not verified

- Real mail. The corpus is synthetic and written to the rules, so precision and recall of 1.0 say the code follows the rules, not that the rules fit real French, Spanish or Italian mail.
- The Playwright, Vitest and Pest snippets in the guide were not run against an app. The curl calls were, against the release build.
- The latency with UI, SSE and MCP clients connected, and under concurrent senders.
- Copying in Firefox and Safari: the journeys run Chromium with clipboard permissions granted.

## UI surfaces for the rating page

Seed the demo (AGENTS.md, Demo) and open the messages below.

| Surface | Route | Selector, action |
| --- | --- | --- |
| Header copy controls | "Your sign-in code" in `auth`, `/messages/<id>` | `[data-demo="copy-code"]`, `[data-demo="copy-link"]`; press `c` and `l` |
| Links and codes tab with a code and a primary link | same message, press `6` | `[data-demo="links-and-codes"]`, rows `[data-demo="extracted-code"]`, `[data-demo="extracted-link"]`, `[data-demo="primary-marker"]` |
| Links and codes tab without a primary | "The winter collection is here" in `shop`, press `6` | `[data-demo="extracted-link"]` with kinds Other and Unsubscribe |
| Disabled tab | "Nightly backup finished" in `reports` | the Links and codes tab in `[data-demo="tabs"]` |
| Help dialog with `c` and `l` | a message with a code, press `?` | the dialog's "Copy the primary code" and "Copy the primary link" rows |
| Phone | 390 px, the sign-in code message, press `6` | as above |

Screenshots: `links-and-codes-{dark,light}-{1440,390}.png`, `links-newsletter-{dark,light}-1440.png`, `help-dark-1440.png`.

## For milestone 06

- `crates/store/src/extract.rs` has the reads (`extraction`, `Window`, `Since`, `Match`) and `apps/server/src/wait.rs` the wait and assert services. The MCP tools and CLI commands can call them as they are.
