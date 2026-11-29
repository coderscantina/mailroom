# Milestone 02: workspace, storage and ingest

Done on 2026-11-29 on branch `task/w2-m02`, on top of `f2ee1f9`. Scope: the seven work steps of [milestone 02](../milestones/02-workspace-storage-and-ingest.md). Raw numbers and commands are in [m02/](m02/).

Every storage and ingest target is met. The ingest rate has the least room: 1,065 to 1,072 msgs/s against 1,000.

## Needs a decision

**Three fixture expectations have a wrong `date`.** `django-allauth-login-code-de`, `django-allauth-verify-de` and `django-password-reset` use the zone `-0000` in their `Date` header. RFC 5322 defines that as UTC, and the mail model says "the `Date` header converted to UTC". The expectations are one hour early (`21:10:00 -0000` is expected as `20:10:00Z`): the Python reference of milestone 01 read `-0000` as the local zone of the machine it ran on. The parser follows the RFC. I did not edit the expectations and did not teach the parser the wrong hour. The two corpus tests check these three dates against the header and say so in a comment.

Fix: change the three `date` values in `fixtures/mail/*.expect.json` to `21:10:00Z`, `21:05:00Z` and `21:00:00Z`, then delete `DATES_READ_AS_LOCAL_TIME` from `crates/mail/tests/corpus.rs` and `apps/server/tests/smtp.rs`.

## Targets

Release build on the reference machine (M1 Pro, 32 GB), `mailroom` at commit `9b1bed9`. The workload is `mailroom-workload`: messages of 51,200 bytes, six in ten HTML with a text alternative, three in ten with a PDF-sized attachment, one in ten plain text. 20 senders are 20 lettre SMTP connections with AUTH PLAIN, spread over 4 inboxes with the default caps.

| Measure | Target | Measured | Result |
| --- | --- | --- | --- |
| Idle RSS, empty data dir | under 20 MB | 6.3 MiB (median of 20 starts, min 6.3, max 6.4) | Met |
| RSS while 20 senders push 50 KB mails | under 60 MB | Peak 29.9 to 30.6 MiB in the three final runs, 25.9 to 34.6 MiB over 25 runs of all builds | Met |
| Sustained ingest, acknowledged after commit | at least 1,000 msgs/s | 1,065, 1,065 and 1,072 msgs/s over 60,000 messages each | Met, by 7% |
| Inbox list at 100k messages | p95 under 50 ms | p95 0.32 ms, max 0.63 ms | Met |
| FTS search at 100k messages | p95 under 50 ms | p95 24.1 ms over 20 queries, worst single query p95 26.9 ms | Met |
| Release binary (macOS arm64) | under 25 MB | 5,892,032 bytes (5.6 MiB), without the web build | Met |
| Cold start to accepting SMTP and HTTP | under 100 ms | p95 11.0 ms on an empty data dir, 6.0 ms on the 100k database, 59 ms at worst after a kill | Met |

The wait latency target belongs to milestone 05.

The machine was not idle for any of this: other jobs ran the whole session, with a load average between 3.5 and 90. The final series ran at 3.5 to 7. Each raw file states the load average next to its numbers.

Commands and raw output:

- Idle RSS, cold start, binary: `mailroom-workload start --bin target/release/mailroom --runs 20`, and the same with `--data-dir` on the 100k database. [m02/start.txt](m02/start.txt). The first start of a newly built binary took 242 ms once, because macOS checks a new executable.
- RSS under load and ingest rate: `mailroom serve --data-dir <empty dir> --smtp-bind 127.0.0.1:12525 --http-bind 127.0.0.1:18525`, then `mailroom-workload send --smtp 127.0.0.1:12525 --senders 20 --count 60000 --size 50k --inboxes 4 --watch-pid <pid>`. RSS is sampled with `ps` every 200 ms. [m02/ingest-smtp.txt](m02/ingest-smtp.txt).
- List and search: `mailroom-workload load --data-dir <dir> --count 100000 --size 50k`, then `mailroom-workload query --data-dir <dir> --runs 200`. Each of 20 queries runs 200 times through `Store::messages` with a page of 50 and the total. [m02/query-100k.txt](m02/query-100k.txt). This is the store alone. Milestone 04 adds HTTP and JSON on top.
- Database size at 100k messages: 2,478 MiB, 25.4 KiB per message. Raw messages are 65% (16.2 KiB each, zstd level 3), the search index 32% (7.9 KiB each).

## The ingest rate

It is the one target without much room, so here is what bounds it.

**What was measured.** With retention at its defaults, each inbox is full after 1,000 messages and every commit deletes as much as it stores. That steady state is what the runs measure. No message failed in any run.

| Workload over SMTP, 20 senders, final build | Rate, msgs/s | Slowest second | Writer thread per message | Ack latency p50, p95 |
| --- | --- | --- | --- | --- |
| Mix 6:3:1 (HTML, attachment, plain text), three runs | 1,065, 1,065, 1,072 | 591 to 690 | 0.85 to 0.86 ms | 11 ms, 51 ms |
| Mix 7:3 without plain-text-only mail | 1,379 | 1,075 | 0.65 ms | 8 ms, 37 ms |
| HTML with text alternative only | 1,260 | 772 | 0.73 ms | 9 ms, 46 ms |
| Attachment only | 2,512 | 2,061 | 0.34 ms | 5 ms, 25 ms |
| 50 KB plain text only | 396 | 152 | 2.38 ms | 39 ms, 109 ms |

The rate is an average over a run of 56 seconds. Single seconds go down to 591 messages when FTS5 merges a large index segment or SQLite checkpoints its log.

**What bounds it.** One thread writes to SQLite, and it is busy. A sample of that thread in the steady state ([m02/profile-writer.txt](m02/profile-writer.txt)):

- 55% FTS5: merging index segments 27%, sorting and writing the segment of each commit 17%, tokenizing 11%.
- 24% writing the write-ahead log and checkpointing it.
- 13% waiting, before the round trips were cut. 8% everything else, including the summary rows and the raw message.

The other threads together use a third of a core, so reading SMTP, parsing and compressing are not the limit. The cost follows the text: a message costs the writer about 0.25 ms plus about 0.3 µs per indexed word. The mix has about 1,700 indexed words per message, and the plain-text tenth of the messages brings 44% of them (a 50 KB plain-text mail is about 7,400 words). At 0.86 ms per message the writer has room for about 1,170 msgs/s.

**How it got there** (mixed workload over SMTP, steady state):

| Change | msgs/s |
| --- | --- |
| FTS5 defaults | 463 |
| Deletes before inserts in a commit, `automerge` 8, `deletemerge` 50, one statement round trip per message | 639 to 940 with the machine's load, 890 in the calmest window |
| A purge in one round trip, the inbox counters in one statement | 980 |
| Eight messages per insert round trip | 981, 1,011 |
| The log checkpointed at 16,000 pages instead of 4,000 | 1,010, 1,079, then 1,065, 1,065, 1,072 |

**If the margin has to grow.** Not needed for the target, listed for Mike:

1. Give the search index its own database file and writer thread. FTS5 work then runs beside the commit of the message instead of in it, and the server still answers 250 only after both. FTS5 is more than half of the writer, so by the profile the ceiling would about double for this mix. Not built or measured. This changes decision 0003 (one database, one writer).
2. Cap the text indexed per message, for example at 16 KiB per body. It bounds the cost of very long mail, and the API contract would have to say that a search misses words past the cap.

Not an option in my view: indexing after the acknowledgement. A test that sends and then searches would sometimes miss its mail.

## What was built

**Step 1, workspace and config.** The foundation had the workspace, profiles and `build.rs`. Added: `config.toml` loading (`--config`, `MAILROOM_CONFIG`, default `~/.config/mailroom/config.toml`), `--max-recipients`, and the order flag, then environment, then file, then default. A key that names a token, password or secret is refused.

**Step 2, SMTP** (`crates/smtp`). A session state machine over any byte stream: EHLO with SIZE, 8BITMIME, SMTPUTF8, PIPELINING and ENHANCEDSTATUSCODES, AUTH PLAIN and LOGIN that accept any credentials, MAIL, RCPT, DATA, RSET, NOOP, VRFY, QUIT. Size limit (552, also from the announced `SIZE=`), recipient limit (452), idle timeout (421). DATA is read into one buffer and dot-stuffing is removed in place. The session answers 250 only after `Handler::deliver` returned an id.

**Step 3, parse and summary** (`crates/mail`). `Mail::parse` builds the parts tree with IMAP-style ids, picks the bodies and attachments, and finds the first parse error. `Mail::ingest` gives what the store keeps: summary, snippet, tags, `X-Inbox`, and the search text. `Mail::structure` gives the tree with sizes and sha256 for reading one message. Text lines for the text and the HTML body follow the mail model. The search language parser is here too (`mailroom_mail::search`).

Where `mail-parser` 1.0 differs from the contract, the code adapts:

- Bodies and attachments are picked by the mail model's rule, not by `mail-parser`'s RFC 8621 lists.
- base64 is decoded by the model's lenient rule and checked for `invalid_base64`.
- Charsets go through `encoding_rs` (WHATWG labels).
- An extended `filename*` wins over a plain `filename` (`mail-parser` joined the two).
- A last child that runs to the end of the input, because its multipart was never closed, loses its final line break as it would before a delimiter.

**Step 4, store** (`crates/store`). One database `mailroom.db`, WAL, `synchronous = NORMAL`, incremental auto-vacuum, migrations through `sqlx::migrate!`. A database with an unknown migration is refused with "written by a newer Mailroom".

- Tables: `inboxes` (settings and counters), `messages` (narrow: what lists sort and filter by), `message_text` (the rest of the summary and the envelope), `message_tags`, `raw` (zstd), and `search` (contentless FTS5 with `inbox`, `subject`, `sender`, `recipients`, `cc`, `bcc`, `body`, `html_text`, `headers`).
- Writer: one task owns the writing connection. Messages waiting together commit in one transaction (up to 64), eight per statement round trip. Parsing and compression happen before the queue, on the caller's task.
- Queue bounds: 64 MiB of raw bytes waiting for a commit, 1,024 jobs. Past either, `commit` is `Busy` and SMTP answers 452.
- Reads: a pool of 4 read-only connections that open on first use.
- Search: the parsed query compiles to one FTS5 query for its text and a SQL condition for the rest. A list is driven from the index in rowid order and stops at the page size.
- Retention: the count cap in the same commit, both caps in `Store::retain(now)`, 500 messages per inbox and transaction. An idle store gives free pages back 1 MiB at a time.
- Disk guard: `commit` returns `InsufficientStorage` when free space is below `--disk-reserve`.

**Step 5, routing** (`apps/server`). The listener maps the AUTH username to the inbox, `default` without one, and the store lets `X-Inbox` win. After the commit it publishes `inbox.created`, `message.added`, `message.deleted` for what the cap removed, and `inbox.counts` at most every 250 ms per inbox. Retention runs every minute.

**Step 6, workload** (`crates/workload`). A seeded generator with Zipf word frequencies and HTML that is one eighth text, and `mailroom-workload` with `send`, `load`, `query`, `start` and `purge`.

**Step 7, measure and tune.** [m02/tuning.txt](m02/tuning.txt) has every run.

| Setting | Chosen | Why |
| --- | --- | --- |
| zstd level | 3 | 2% smaller than level 1 for 2% more CPU. Level 6 gains another 2% for 20% more CPU |
| Writer page cache | 4 MiB | 2, 8 and 32 MiB ingest at the same speed, and RSS grows with it |
| Read connection cache | 2 MiB each | 16 MiB took the query process from 47 to 123 MB |
| mmap | off | No gain for ingest or search, and mapped pages count as RSS (178 MB with 256 MiB) |
| Batch size | up to 64 | 1 message per commit costs the writer 1.21 ms per message, 8 or more 0.84 ms |
| Queue bounds | 64 MiB, 1,024 jobs | 20 senders of 50 KB mail hold about 1 MiB. The bound is for bursts of large mail |
| `synchronous` | NORMAL | FULL costs a quarter of the rate. A commit survives a killed process either way |
| FTS5 merging | `automerge` 8, `deletemerge` 50 | The defaults halved the rate under retention. `automerge` 0 is 7% faster but stalls for 0.35 s and lets the index grow to four times its size |
| Write-ahead log | checkpoint at 16,000 pages (64 MiB) | A quarter as many fsyncs as at 4,000, about 5% more ingest. A start after a kill with a full log took 24 to 59 ms |
| Statement round trips | 8 messages per insert, 1 per purge | Each costs the writer about 50 µs of waiting. 45 per commit became about 12 |
| Purge batch | 500 messages | 91 ms per batch. 100 costs 46 ms per batch and takes 2.5 times as long in all |
| Vacuum | 1 MiB steps while idle | A 16 MiB step blocked the writer for 0.3 s |

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| Every fixture ingests over SMTP and its stored summary matches | `apps/server/tests/smtp.rs`, `every_fixture_ingests_over_smtp_to_its_expected_summary`: all 45 fixtures sent with lettre, summary compared field by field, stored bytes compared with the sent bytes. `crates/mail/tests/corpus.rs` compares bodies, the parts tree with sizes and hashes, attachments and `parse_error` for all 45 |
| AUTH user `shop` lands in `shop`, no AUTH in `default`, `X-Inbox` overrides both | `the_auth_username_picks_the_inbox_and_x_inbox_overrides_it`: PLAIN, LOGIN, no AUTH, header over AUTH, header alone, with the hub events |
| 250 only after commit, a kill loses no acknowledged message | `apps/server/tests/kill.rs`: starts the `mailroom` binary, 8 senders, SIGKILL after 400 acknowledgements, reopens the data dir. Passed in eight runs, with 401 and 407 acknowledged messages in the two that printed, all stored |
| Retention keeps each inbox within its caps under `dev-clock` | `retention_keeps_each_inbox_within_its_count_and_age_caps` (with `--features dev-clock`), plus four store tests in `crates/store/tests/retention.rs` |
| Numbers reported against every storage and ingest target | The targets table above |

Limits of the first row, each stated in the test:

- `link_count` and `code_count` are not compared. Extraction is milestone 05.
- The three `-0000` dates are compared with the header, see above.
- `broken-truncated-base64.eml` does not end in a line break. SMTP carries lines, so it arrives two bytes longer, and the test expects `size` plus 2.

The search test table of the API contract passes twice: all 45 rows in the parser (`crates/mail/src/search.rs`) and all 45 against a store with four messages (`crates/store/tests/search.rs`), the 13 error rows with position and length.

## Checks

- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean, also with `--features mailroom-server/dev-clock`.
- `cargo test --workspace`: 64 passed. With `--features mailroom-server/dev-clock`: 65 passed.

## Changes outside my ownership

All additive, for the integrator to reconcile with milestone 03:

- `Cargo.toml` (root): new pins `base64`, `encoding_rs`, `fastrand`, `fs4`, `html-escape`, `memchr`, `sha2`, `toml`. `mail-parser` without default features. **The `lettre` pin did not compile**: `tokio1-rustls` needs a crypto provider and a certificate source, so `ring` and `rustls-native-certs` were added. Milestone 08 should confirm the certificate source for release.
- `Cargo.lock`: regenerated.
- `apps/server/Cargo.toml`: `mailroom-smtp`, `toml`, dev-dependencies `lettre`, `serde_json`, `tempfile` and tokio `test-util`.
- `apps/server/src/main.rs`: `Cli::parse()` became `Cli::load()`, which reads `config.toml`.
- `apps/server/src/lib.rs`: `pub mod ingest`, the retention timer task, and `state.store.close()` at the end of `serve`.
- `apps/server/src/state.rs`: `State.counts` (the throttle for `inbox.counts`) and `..StoreOptions::default()`.
- New file `apps/server/src/ingest.rs`.

Not touched: `crates/api`, `apps/server/src/http/`, `apps/server/src/hub.rs`, `apps/web`, the fixtures and the contracts.

## Interfaces for the next milestones

`mailroom_store`:

- `Store::commit(IngestedMessage) -> Committed`. `IngestedMessage.inbox` is the inbox of the session, and an `X-Inbox` header wins over it. `Committed.deleted` is new: ids the count cap removed in that commit.
- `Store::messages(inbox, &Search, before, limit) -> Page<MessageSummary>`, `Store::inboxes()`, `Store::raw(id)`, `Store::stats()` (for `GET /api/info`), `Store::retain(now) -> Vec<Purged>`, `Store::set_retention(inbox, Retention, now)`, `Store::close()`.
- `StoreError::Unimplemented` is gone. New: `Database`, `NewerDatabase`, `Closed`. `InvalidQuery` carries the parser's position, length and expected.
- `StoreOptions` has a `tuning` field, so build it with `..StoreOptions::default()`.

`mailroom_server::ingest::ingest(&state, message)` commits and publishes the events. `POST /api/messages` should call it.

**For 03.** `store.inboxes()` works and is the cheapest read for `/healthz`. `inbox.counts` comes from `State.counts`, a `CountsThrottle`: anything else that changes counts should go through it. The hub gets one `message.added` per message, up to 1,000 a second in a burst, and its capacity is 1,024.

**For 04.** `message_text` already holds `mail_from`, `rcpt_to`, `smtp_username`, `client_addr`, `helo` and `parse_error` for the detail. `Mail::parse(raw)` then `structure()`, `text()`, `html()` and `headers()` give the rest from `Store::raw`. `mailroom_mail::Part` and `Attachment` are plain structs, not wire types: `crates/api` needs its own or takes these. Read flag, tags and deletes have to go through the writer, which keeps the inbox counters: add jobs next to `SetRetention`. The query limits (1,000 characters, 50 terms, 8 levels) are enforced by the parser as `invalid_query`, where the API contract says `invalid_request`.

**For 05.** `messages.link_count` and `code_count` exist and are 0. `has:link` and `has:code` already filter on them. Extraction results need their own tables in a new migration, and `insert_message` in `crates/store/src/writer.rs` is where the counts get set. `mailroom_mail::text_lines` and `html_lines` are the text lines the extractors read. Note for the code rules: line breaks in the HTML source are whitespace, only block tags break a line.

**For 07.** `mailroom_smtp::Handler` has one method, `deliver`. Auth file, chaos and TLS need hooks there. AUTH is offered without TLS today. `Store::set_retention` is the only settings write so far, and `inboxes.plus_address_tags` is read at commit but has no setter.

## Follow-ups I noticed and did not do

- A closed stderr kills the server on its next log line: `tracing-subscriber` reports the failed write with `eprintln!`, which panics. `main.rs` could turn that off with `log_internal_errors(false)`.
- `docs/contracts/mail-model.md` still says milestone 02 "measures how big the batches should be": 500, see above. Decision 0003 can name zstd level 3.
- `docs/STATUS.md` and the milestone index are not updated. Both are shared with milestone 03, so the integrator should write them.
- The FTS5 index holds every header line, including `Received` chains and signatures of real mail. Those are many unique words per message. Worth measuring with captured mail once there is some.

## Not verified

- No run on an idle machine. The final series ran at a load average of 3.5 to 7, with one core taken by another program throughout.
- The ingest target holds as an average over a run. Single seconds were as low as 591 messages.
- No measurement with HTTP clients, SSE or the UI connected. Milestone 11 repeats the targets with them.
- Messages near the 25 MB limit were not load tested. One of 64 KB against a 4 KiB queue is covered by a test.
- Linux and Windows builds. `mailroom-workload` reads the writer thread's CPU time with `ps -M`, which only macOS has.
- A power loss. `synchronous = NORMAL` protects a commit against a killed process, not against losing power before the next checkpoint.

## Progress log

- Step 3 (parse and summary): `crates/mail` parses all 45 fixtures to their expectations.
- Step 3 (search language): the parser passes all 45 rows of the test table.
- Step 2 (SMTP): the session state machine passes its tests.
- Step 4 (store): writer, read pool, FTS5 search, zstd, retention, vacuum and disk guard built. The search table passes against the store.
- Steps 1 and 5 (config and routing): `config.toml` loads under flags and env. The corpus ingests over SMTP with lettre, and the kill test passes.
- Step 6 (workload): `mailroom-workload` has `send`, `load`, `query` and `start`.
- Step 7, first pass: profiled the writer, reworked the commit order, the FTS5 merge settings and the query plans. Search p95 at 100k went from 188 ms to 24 ms.
- Step 7, second pass: settled the defaults, timed purges and vacuum. Mixed ingest over SMTP was at 890 msgs/s.
- Step 7, third pass: cut the writer's statement round trips and raised the log checkpoint. Mixed ingest over SMTP is at 1,065 to 1,072 msgs/s. Final measurements taken.
