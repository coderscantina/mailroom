# Status

Updated 2026-11-29. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: milestones 01 to 04, SIGTERM shutdown, and trace headers out of the search index with a one-time rebuild on start. No remote until milestone 11 passes.
- `milestone/w3`: an older commit of `main`; delete it after 05 lands.
- `task/w3-m05` in worktree `.claude/worktrees/m05`: milestone 05, being finished by a new agent that keeps the earlier tab work. It also closes the code extraction gaps Mike picked on 2026-11-29: codes in the subject, French, Spanish and Italian keywords, lowercase codes only next to a keyword and with a digit. It merges `main` before its final checks, then lands on `main`.

## Uncommitted work

Only in the m05 worktree, owned by its agent.

## Running

- The milestone 05 agent, in its worktree with its own `target/`.

## Waiting on Mike

None.

## Settled on 2026-11-29

- Shell rating fixes (empty state 7, layout 7, sidebar 7) go into one wave 4 polish task (Sonnet): a bigger empty inbox state with host, port, the username-names-the-inbox rule, copy buttons and snippets for Laravel `.env`, Node nodemailer and generic SMTP; sidebar rows at 28px; three logo variants on the wave 4 rating page, the winner goes into favicon, frame and README.
- The read-row rule stays as in design.md. The V1Per pin stays as provenance only.
- The wave 3 rating page covers only surfaces no variants round rated: the Links and codes tab, Attachments, Source, Headers and the bulk bar.
- If milestone 11 measures ingest under 1,000 msg/s, one optimization pass, then the numbers go to Mike.
- Milestone 11 runs the list and reader journeys in WebKit too, plus a Firefox smoke run.

## Next

1. Milestone 05 lands on `main` with its checks, then the wave 3 rating page for the surfaces above.
2. Wave 4: 06, 07 (Fable), 08, 09, 10 and the polish task in parallel.
3. Wave 5: milestone 11, then the GitHub remote and the first release on Mike's go.
