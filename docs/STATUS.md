# Status

Updated 2026-11-29. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: milestones 01 to 10, the shell polish, the wave 4 decisions and the wave 4 follow-ups (merged on Mike's go, 2026-11-29).
- `integration/w5` in worktree `.claude/worktrees/w5-int`: milestone 11 so far. The user guide (`docs/guide/`, with a test that fails when a flag or `MAILROOM_*` variable is undocumented) and the security pass (`docs/evidence/m11/security.md`, five fixes: HTTP-to-SMTP injection, a cap of ten wrong SMTP logins, an exact 4,096 byte line limit, a 30 s release timeout, a strict Host parse).
- The security decisions and the gate measurements are merged into `integration/w5` (`docs/evidence/m11-release-gate.md`): five targets pass, ingest 782 to 816 msgs/s with everything connected (target relaxed to 750 by Mike), RSS 56.8 to 58.8 MiB (targets now in MiB), every journey on macOS and Linux musl, WebKit 16 of 17 (a ResizeObserver log from a dependency), Firefox smoke only on Linux. `.cargo/config.toml` turns SQLite memory statistics off, which took ingest from about 470 to about 800.
- `task/w5-mimalloc` in `.claude/worktrees/m11-mimalloc`: Sonnet switches musl builds to mimalloc (Linux musl ingest was 321 msgs/s) and measures again.
- `task/w5-shots` in `.claude/worktrees/m11-shots`: Sonnet takes the dark README screenshots and the demo GIF.

## Uncommitted work

Only in the two milestone 11 worktrees, owned by their agents.

## Running

- The mimalloc and screenshot agents.

## Waiting on Mike

- The go to merge `integration/w5` into `main` once milestone 11 passes.
- `HOMEBREW_TAP_TOKEN` once the repo exists.

## Settled on 2026-11-29

- Gate decisions: sustained ingest relaxed to 750 msgs/s for the first release, memory targets in MiB, mimalloc on musl targets.
- Security decisions: refuse `Sec-Fetch-Site: cross-site` on `/api`, `/mcp` and message routes; a reverse proxy works through `--allow-host`, which needs a token like a network bind; UI framing stays allowed (Claude's reading of "allow reverse proxy through nginx, otherwise refuse"); tokens need 16 characters; a TLS proxy note in the guide; a startup warning for open SMTP on a network bind; a new data dir is 0700; the default log filter is `info,rmcp=warn`.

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

1. Done: the gate measurements and journeys: the targets on this M1 Pro with a release build and the workload, UI on SSE, two MCP sessions and ten waits; the journeys on macOS and Linux (Docker), WebKit for list and reader, a Firefox smoke run, a Linux ingest run for musl. Ingest under 1,000 msg/s gets one optimization pass, then the numbers go to Mike.
2. Merge mimalloc and the screenshots, mark 11 complete, ask Mike to merge `integration/w5` into `main`.
3. Mike decides on the first public release, the GitHub remote and the tap.
4. Gate follow-ups: the WebKit ResizeObserver log, Firefox on macOS, why the binary grew from 10.9 to 17.3 MB and idle RSS from 6.3 to 14.9 MiB, AGENTS.md notes for the browser projects and `MAILROOM_E2E_BIN`.
5. Security follow-ups: `cargo deny` in CI with a `deny.toml`, accept a lowercase `bearer` scheme, answer two Host headers with 400.
