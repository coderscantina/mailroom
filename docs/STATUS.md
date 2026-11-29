# Status

Updated 2026-11-29. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

`main` is the only branch, with no remote; Mike keeps the repo local for now. Waves 1 and 2 are merged: milestones 01 (contracts, corpus, sources), 02 (storage, SMTP ingest, search) and 03 (web shell, API export, live events). All Rust checks, the export drift check, the web typecheck, lint, unit tests and the 20 e2e journeys passed on the merged tree. Wave 3 branches from `main`.

## Uncommitted work

None.

## Running

None.

## Waiting on Mike

- Scores for the wave 2 shell rating page: https://claude.ai/artifact/6mQRppvR6kgaNMkXqBhgPE. Fixes for anything under 8 go into wave 3.
- The V1Per pin `fc5aadc4` is an unpushed commit in V1Per's local checkout.

## Next

1. Wave 3: [milestone 04](milestones/04-inbox-and-reader.md) (inbox and reader) and [milestone 05](milestones/05-extraction-wait-and-assert.md) (extraction, wait and assert) in parallel, both on Opus at medium effort.
2. Wave 4: 06, 07 (Fable), 08, 09 and 10 in parallel.
