# Status

Updated 2026-11-29. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: waves 1 and 2 (milestones 01, 02, 03). No remote; Mike keeps the repo local for now.
- `milestone/w3`: the wave 3 integration branch. Holds milestone 04 (inbox list, reader, demo seed), merged and checked by its task (101 Rust tests, 35 e2e journeys with axe), plus the read-row contrast rule in design.md. Merge into `main` once 05 is in and the full suite passes.
- `task/w3-m05` in worktree `.claude/worktrees/m05`: milestone 05, unfinished. The implementing agent stopped on the weekly usage limit (resets 5am Europe/Vienna). Committed: extraction at ingest, link and code storage (migration 0003), wait and assert. Uncommitted in the worktree: the Links and codes tab (`LinksAndCodesTab.vue`, `useLinksAndCodes.ts`, `extracted.ts` with a test) and edits to `ReaderPane.vue`, `client.ts`, `query-keys.ts` and the locale files. Still to do: finish the tab, `docs/guide/testing.md`, the wait latency measurement (p95 under 20 ms over 1,000 waits, release build), the evidence report and checks. Resume the same agent with SendMessage rather than starting over.

## Uncommitted work

Only in the m05 worktree, see above.

## Running

None.

## Waiting on Mike

- Scores for the wave 2 shell rating page: https://claude.ai/artifact/6mQRppvR6kgaNMkXqBhgPE.
- A look at the read-row rule change in [design.md](design.md#inbox-list-and-unread-rows): only sender and subject dim, for AA contrast.
- The V1Per pin `fc5aadc4` is an unpushed commit in V1Per's local checkout.

## Next

1. Resume milestone 05 after the limit resets, then merge it into `milestone/w3` and wire its tab into 04's reader: `links` and `codes` on `MessageDetail`, `facts.code` and `facts.link` in `ReaderPane.vue`, `available.links` in `ReaderTabs.vue`, the `c` and `l` keys, and extraction rows in the writer's `purge`.
2. Full check suite, the wave 3 rating page, merge to `main`.
3. Wave 4: 06, 07 (Fable), 08, 09 and 10 in parallel.
