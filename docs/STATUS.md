# Status

Updated 2026-11-29. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: milestones 01 to 05 (wave 3 done), SIGTERM shutdown, trace headers out of the search index, and `MAILROOM_E2E_PORT_OFFSET` for parallel e2e runs. No remote until milestone 11 passes.
- `integration/w4`: wave 4 integration branch, at `main` so far. Task branches merge here, then the wave merges into `main`.
- Wave 4 task branches, each in `.claude/worktrees/<task>` with its own `target/` and e2e port offset: `task/w4-m06` (offset 200), `task/w4-m07` (300, Fable high), `task/w4-m08` (400), `task/w4-m09` (500), `task/w4-m10` (600), `task/w4-polish` (700, Sonnet). Migrations: 07 takes 0004, 08 takes 0005, 09 takes 0006.

## Uncommitted work

Only in the wave 4 worktrees, owned by their agents.

## Running

- Six wave 4 agents, one per task branch above.

## Waiting on Mike

- Scores for the wave 3 rating page: https://claude.ai/artifact/XFtDLhZnhPXY6yC7TrptVP

## Settled on 2026-11-29

- Shell rating fixes (empty state 7, layout 7, sidebar 7) go into one wave 4 polish task (Sonnet): a bigger empty inbox state with host, port, the username-names-the-inbox rule, copy buttons and snippets for Laravel `.env`, Node nodemailer and generic SMTP; sidebar rows at 28px; three logo variants on the wave 4 rating page, the winner goes into favicon, frame and README.
- The read-row rule stays as in design.md. The V1Per pin stays as provenance only.
- The wave 3 rating page covers only surfaces no variants round rated: the Links and codes tab, Attachments, Source, Headers and the bulk bar.
- If milestone 11 measures ingest under 1,000 msg/s, one optimization pass, then the numbers go to Mike.
- Milestone 11 runs the list and reader journeys in WebKit too, plus a Firefox smoke run.

## Known from milestone 05

- A Bun benchmark sender stalled at about the 58th 50 KB one-line message in one session, every time. A Python sender did not. Likely the script, but the SMTP server is not proven clean for long lines.
- Link kind words (reset, verify, sign-in) are English and German only.

## Next

1. Merge each wave 4 task into `integration/w4` as it finishes, regenerate types, run the full suite, then the wave 4 rating page (with the three logo variants) and merge into `main`.
2. Fix wave 3 rating items under 8.
3. Wave 5: milestone 11, then the GitHub remote and the first release on Mike's go.
