# 0003: SQLite with FTS5 and compressed raw messages in a persistent data dir

Status: Adopted by Mike on 2026-11-28.

## Problem

Mail has to survive restarts and stay searchable at 100k messages, while memory stays under 20 MB idle and 60 MB under load.

## Constraints

- [Targets](../technical-briefing.md#targets): 1,000 msgs/s ingest, list and search p95 under 50 ms at 100k messages.
- One process and one data dir, with no external database.
- Mailpit searches with `LIKE` over text columns, which is a full scan on large mailboxes.

## Choice

- One SQLite database, `mailroom.db`, in the per-user data dir, in WAL mode. sqlx with the bundled SQLite and FTS5.
- Tables: inboxes with their settings, messages (the summary), an FTS5 index (subject, addresses, text, HTML text), compressed raw messages (zstd, level settled in 02), tags, extraction results, releases, and schema version.
- Parts are cut from the decompressed raw message on read, so parsed bodies are never stored twice.
- One writer task batches commits. A message is acknowledged over SMTP only after its commit.
- Retention per inbox by count and age, defaulting to 1,000 messages and 7 days ([mail model](../contracts/mail-model.md#retention)).
- A disk reserve guard refuses ingest with 452 when free space is below a threshold (default 1 GiB, `--disk-reserve`).

## Rejected alternatives

- A temporary database by default, as Mailpit does: mail would be lost on restart. Mike chose persistence.
- In memory only: memory grows with mail, which goes against the footprint goal.
- Raw `.eml` files next to the database: there are two stores to keep consistent, and many small files.
- Tantivy for search: more memory and a second index to keep in sync. FTS5 is enough at this scale until 02 shows otherwise.

## Consequences

- Milestone 02 measures ingest, memory, search latency and database size with the generated workload, and sets the SQLite cache size, mmap and zstd level from the results.
- Memory budgets cap the SQLite page cache and the ingest queue explicitly.

## Affected contracts

[Mail model](../contracts/mail-model.md), [technical briefing](../technical-briefing.md#data-and-compatibility), milestone [02](../milestones/02-workspace-storage-and-ingest.md).
