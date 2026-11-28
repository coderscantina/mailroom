# Milestone 02: Workspace, storage and ingest

## Outcome

`mailroom serve` accepts mail over plain SMTP on 127.0.0.1:1025, routes it to inboxes by AUTH username, stores it in SQLite, and applies retention. The storage design is measured against the targets before the UI builds on it.

## Dependencies and ownership

Requires 01. Storage owns `crates/store`, `crates/workload` and migrations. Mail owns `crates/smtp` and `crates/mail` (parse and summary only). Integration owns the workspace root, `apps/server` startup and config.

## Work

1. Scaffold the Cargo workspace from the V1Per layout: profiles, `build.rs` with version and git sha, clap config with `MAILROOM_*` env and `config.toml` loading, tracing, and the `dev-clock` feature.
2. Build the SMTP session state machine with EHLO, SIZE, 8BITMIME, SMTPUTF8, PIPELINING, and AUTH PLAIN and LOGIN with accept-any. Add size and recipient limits and a streaming DATA reader.
3. Build parse and summary in `crates/mail` against the fixture corpus.
4. Build the store: migrations, the single writer with batched commits, the read pool, FTS5 search through the 01 grammar, zstd raw storage, per-inbox retention, incremental vacuum, and the disk reserve guard.
5. Build inbox routing per [0004](../decisions/0004-inbox-routing.md), with acknowledgement only after commit.
6. Build `crates/workload`: generated messages of a given size mix, sent by N concurrent SMTP clients, plus a bulk loader for 100k messages.
7. Measure: idle RSS, RSS under 20 senders, ingest rate, list and search p95 at 100k, database size, and cold start. Tune the SQLite cache, mmap, the zstd level, batch sizes and queue bounds.

## Acceptance criteria

- Every fixture in the corpus ingests over SMTP and its stored summary matches the expectation.
- Mail with AUTH user `shop` lands in `shop`, mail with no AUTH in `default`, and an `X-Inbox` header overrides both.
- The server answers 250 only after commit. Killing the process during ingest loses no acknowledged message.
- Retention keeps each inbox within its count and age caps under `dev-clock`.
- The measured numbers are reported against every storage and ingest target in the [briefing](../technical-briefing.md#targets). A missed target comes with its root cause and options.

## Evidence and handoff

The report goes to `docs/evidence/m02-workspace-storage-and-ingest.md` with the workload commands and raw numbers. 04, 05 and 07 build on the store and the SMTP crate.
