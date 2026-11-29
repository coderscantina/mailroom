# Status

Updated 2026-11-29. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: milestones 01 to 05 (wave 3 done), SIGTERM shutdown, trace headers out of the search index, and `MAILROOM_E2E_PORT_OFFSET` for parallel e2e runs. No remote until milestone 11 passes.
- `integration/w4` in worktree `.claude/worktrees/w4-int`: milestones 06 to 10 and the shell polish, merged and checked together (178 Rust tests, 76 with `dev-clock`, 27 web unit tests, 52 e2e journeys). On top: the checks follow-up (one-time links skipped by default, the HTML score as a quiet hint), `mailroom-sendmail` as a sendmail name, an empty relay allowlist blocks every release, tag rules on their own route in the contract. Merges into `main` after the wave 4 rating page, on Mike's go.

## Uncommitted work

None.

## Running

None.

## Waiting on Mike

- Scores for the wave 3 rating page: https://claude.ai/artifact/XFtDLhZnhPXY6yC7TrptVP
- Scores for the wave 4 rating page, including the logo pick: https://claude.ai/artifact/7c1xqqUftYF5k6WoZ8U9G4
- The go to merge `integration/w4` into `main`.

## Settled on 2026-11-29

- Wave 4 answers: an empty relay allowlist blocks every release (`*` allows any), tag rules keep their own `/rules` route, Linux builds stay static musl, the SMTP auth file keeps `{PLAIN}` entries for CRAM-MD5, the link check skips one-time links by default, the HTML score is a hint.
- Still open for Mike: the `HOMEBREW_TAP_TOKEN` secret once the repo exists.

- Shell rating fixes (empty state 7, layout 7, sidebar 7) go into one wave 4 polish task (Sonnet): a bigger empty inbox state with host, port, the username-names-the-inbox rule, copy buttons and snippets for Laravel `.env`, Node nodemailer and generic SMTP; sidebar rows at 28px; three logo variants on the wave 4 rating page, the winner goes into favicon, frame and README.
- The read-row rule stays as in design.md. The V1Per pin stays as provenance only.
- The wave 3 rating page covers only surfaces no variants round rated: the Links and codes tab, Attachments, Source, Headers and the bulk bar.
- If milestone 11 measures ingest under 1,000 msg/s, one optimization pass, then the numbers go to Mike.
- Milestone 11 runs the list and reader journeys in WebKit too, plus a Firefox smoke run.

## Known from milestone 05

- A Bun benchmark sender stalled at about the 58th 50 KB one-line message in one session, every time. A Python sender did not. Likely the script, but the SMTP server is not proven clean for long lines.
- Link kind words (reset, verify, sign-in) are English and German only.

## Next

1. Merge `integration/w4` into `main` on Mike's go, then fix wave 3 and wave 4 rating items under 8, wire the winning logo, and write the settled rules (28px rows, empty guide) into design.md.
2. The follow-ups from wave 4: the copy-code button label (axe), `text-destructive` contrast in light, the MCP `release_message` tool, one TLS mode enum, the rules editor inside inbox settings, the caniemail notice in archives, the skipped row's 0 ms and wrapping label, and the testing guide for wait, sendmail and MCP.
3. Wave 5: milestone 11, then the GitHub remote and the first release on Mike's go.
