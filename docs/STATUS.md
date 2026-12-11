# Status

Updated 2026-12-11. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: milestones 01 to 11, all complete, pushed to the private repo https://github.com/coderscantina/mailroom (created 2026-11-29, `origin`). No other branches or worktrees.

## Uncommitted work

None. On 2026-12-11 four commits landed on `main` for the first release: Rust 1.100.1, the extraction fix for "Coder", copyright years and newsletter sign-ups, dates in the system's region and hour cycle, and the row context menu with a read toggle in the reader. Mail stored before the extraction fix keeps its old links and codes.

## Running

None.

## Waiting on Mike

- The first public release: make the repo public, set the release secrets (Apple signing and notarization, `HOMEBREW_TAP_TOKEN`), then run `scripts/release.sh`.
- CI has not run yet: GitHub started no run for the initial push, and `ci.yml` has no `workflow_dispatch`. The next push that touches code runs it.

## Settled on 2026-11-29

- Gate decisions: sustained ingest relaxed to 750 msgs/s for the first release, memory targets in MiB, mimalloc on musl targets, targets hold on the reference Mac only (Linux in a VM: 508 to 563 msgs/s with everything connected, about 615 bare).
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

1. The first public release on Mike's go (see Waiting on Mike). Unverified until then: the tagged release run, signing and notarization, the Windows build, the tap update, Gatekeeper on a downloaded archive.
2. Follow-ups, none blocking:
   - The reader header says "Checks pass" above a list of unsupported features when the score is 75 or more; consider "Score 89" when issues exist.
   - WebKit logs "ResizeObserver loop completed" from a dependency (1 of 17 WebKit journeys); Firefox won't launch on this Mac.
   - The binary grew from 10.9 to 17.3 MB since milestone 10 and idle RSS from 6.3 to 14.9 MiB since milestone 02; both within target, not investigated.
   - AGENTS.md could document the `webkit` and `firefox` Playwright projects and `MAILROOM_E2E_BIN`.
   - Security: `cargo deny` in CI with a `deny.toml`, accept a lowercase `bearer` scheme, answer two Host headers with 400.
   - mimalloc's purge delay is set by option index; recheck it when bumping the pinned `mimalloc = "=0.1.52"`.
   - A bare-metal Linux ingest run, and Linux x64 and Windows journeys.
   - Real agent clients (Claude Code, Cursor, Codex) against the MCP config in `docs/guide/mcp.md`.
