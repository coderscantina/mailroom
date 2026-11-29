# Status

Updated 2026-11-29. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: milestones 01 to 10, the shell polish (logo C, 28px sidebar rows, the empty inbox guide in the reader area), the checks follow-up and the wave 4 decisions. No other branches or worktrees. No remote until milestone 11 passes.

## Uncommitted work

None.

## Running

None.

## Waiting on Mike

- The go to start wave 5 (milestone 11), with the wave 4 follow-ups below.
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

1. Wave 4 follow-ups: the copy-code button label (axe fails on any message with a code), `text-destructive` contrast in light (`TokenPrompt.vue`), the MCP `release_message` tool, one TLS mode enum for SMTP and relay, the rules editor inside inbox settings, the caniemail notice in release archives, the skipped link row's 0 ms and wrapping label, and the testing guide for `mailroom wait`, sendmail and MCP.
2. Wave 5: milestone 11, the release gate. Then the GitHub remote and the first release on Mike's go.
