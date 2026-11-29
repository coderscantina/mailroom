# Status

Updated 2026-11-29. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: milestones 01 to 10, the shell polish and the wave 4 decisions.
- `integration/w4b`: the wave 4 follow-ups, checked together (180 Rust tests, 28 web unit tests, 53 e2e journeys): the copy-code accessible name, light `--destructive` at red-700 for AA, the skipped link row, tag rules inside inbox settings, the MCP `release_message` tool, one `TlsMode` for SMTP and the relay, `THIRD_PARTY_NOTICES` in release archives, and the testing guide for wait, sendmail and MCP. Waits for Mike's go to merge into `main`.
- `integration/w5`: milestone 11, branched from `integration/w4b`. Task branches in `.claude/worktrees/<task>`: `task/w5-security` (Fable high, port offset 400) and `task/w5-docs` (Sonnet, the user guide and a test against `--help`). The performance targets and journeys run after both, alone on the machine, so builds don't skew the numbers.

## Uncommitted work

Only in the milestone 11 worktrees, owned by their agents.

## Running

- The milestone 11 security and guide agents.

## Waiting on Mike

- The go to merge `integration/w4b` (and later `integration/w5`) into `main`.
- `HOMEBREW_TAP_TOKEN` once the repo exists.

## Settled on 2026-11-29

- Wave 4 answers: an empty relay allowlist blocks every release (`*` allows any), tag rules keep their own `/rules` route, Linux builds stay static musl, the SMTP auth file keeps `{PLAIN}` entries for CRAM-MD5, the link check skips one-time links by default, the HTML score is a hint.
- Ratings: wave 3 all 9. Wave 4 all 9 except the empty guide (6, moved to the reader area) and logo B (6). Logo C ships.

- Shell rating fixes (empty state 7, layout 7, sidebar 7) go into one wave 4 polish task (Sonnet): a bigger empty inbox state with host, port, the username-names-the-inbox rule, copy buttons and snippets for Laravel `.env`, Node nodemailer and generic SMTP; sidebar rows at 28px; three logo variants on the wave 4 rating page, the winner goes into favicon, frame and README.
- The read-row rule stays as in design.md. The V1Per pin stays as provenance only.
- The wave 3 rating page covers only surfaces no variants round rated: the Links and codes tab, Attachments, Source, Headers and the bulk bar.
- If milestone 11 measures ingest under 1,000 msg/s, one optimization pass, then the numbers go to Mike.
- Milestone 11 runs the list and reader journeys in WebKit too, plus a Firefox smoke run.

## Known from milestone 05

- A Bun benchmark sender stalled at about the 58th 50 KB one-line message in one session, every time. A Python sender did not. Likely the script, but the SMTP server is not proven clean for long lines.
- Link kind words (reset, verify, sign-in) are English and German only.

## Next

1. Merge the security and guide branches into `integration/w5`, then run the gate measurements and journeys alone (Opus): the targets on this M1 Pro with a release build and the workload, UI on SSE, two MCP sessions and ten waits; the journeys on macOS and Linux (Docker), WebKit for list and reader, a Firefox smoke run, a Linux ingest run for musl. Ingest under 1,000 msg/s gets one optimization pass, then the numbers go to Mike.
2. README dark screenshots and the demo GIF, then the gate report `docs/evidence/m11-release-gate.md`.
3. Mike decides on the first public release, the GitHub remote and the tap.
