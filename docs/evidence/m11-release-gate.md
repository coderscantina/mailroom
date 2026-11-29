# Milestone 11: release gate, targets and journeys

Run on 2026-11-29 on branch `task/w5-gate`, from `6afe002`. Scope: work items 1 and 2 of [milestone 11](../milestones/11-release-gate.md). The security pass, item 3, is in [m11/security.md](m11/security.md). Raw output and commands are in [m11/](m11/).

Machine: the reference machine, Apple M1 Pro, 10 cores, 32 GB, macOS 27.2. Rust 1.100.0, Bun 1.4.5, PHP 8.5.13, Playwright 1.64.1. Linux ran in Docker 29.8.2 on OrbStack, arm64 native, in a VM with 10 CPUs and 4 GiB. No other agent ran and nothing else compiled while a measurement ran. An unrelated PHP process held one core at about 100% for the whole session; every raw file gives the load average.

## Result

Five of seven targets are met. Sustained ingest is not: it runs at 782 to 816 msgs/s with everything connected, after one optimization pass that raised it from 459 to 483 msgs/s. RSS under 20 senders is met if "MB" means MiB, as milestone 02 read it, and sits right at the line in SI megabytes. Both go to Mike, see [open decisions](#open-decisions).

Every journey passes on macOS and on Linux with the static musl build. Windows was not run: there is no Windows machine or VM here.

The Linux musl build ingests at 321 msgs/s, against 710 for a glibc build in the same VM and 852 on macOS. The musl allocator is the cost. It is fixed with mimalloc, see [Linux musl with mimalloc](#linux-musl-with-mimalloc).

## Targets

macOS, release build with the optimization pass (`target/release/mailroom`, 6afe002 plus `.cargo/config.toml`). "Companions" means what the milestone asks for, all connected while the workload runs: a headless Chromium on the `load-0` inbox with its event stream, two MCP sessions (one over streamable HTTP, one through `mailroom mcp`) and ten concurrent `GET /api/wait`. The workload is `mailroom-workload`, as in [milestone 02](m02-workspace-storage-and-ingest.md): 51,200 byte messages, six in ten HTML with a text part, three in ten with an attachment, one in ten plain text, from 20 lettre connections over 4 inboxes with the default caps.

| Measure | Target | Measured | Result |
| --- | --- | --- | --- |
| Idle RSS, empty data dir | under 20 MB | 14.9 MiB median of 20 starts, twice (min 14.8, max 15.0) | Met |
| RSS while 20 senders push 50 KB mail | under 60 MB | With companions: peak 56.8 to 58.8 MiB over five runs (59.6 to 61.7 MB). Bare: 41.1 to 43.2 MiB | Met in MiB, by 1.2 MiB at worst. In SI MB, four of five companion runs are over |
| Sustained ingest, acknowledged after commit | at least 1,000 msgs/s | With companions: 782, 792, 794, 799, 816 msgs/s over 60,000 messages each. Bare: 850, 855 | Missed by 18 to 22% |
| Inbox list and FTS search at 100k messages | p95 under 50 ms | Over HTTP with companions: p95 23.9 ms over 4,000 requests, worst query p95 26.1 ms. Store alone: 22.7 ms, worst 25.4 ms | Met |
| Wait: SMTP ack to wait response | p95 under 20 ms | With companions: p95 0.59 ms (1 KB mail) and 0.49 ms (50 KB mail) over 1,000 rounds. During sustained ingest: p95 2.95 ms, max 8.26 ms over 3,000 rounds | Met |
| Release binary size (macOS arm64) | under 25 MB | 17,291,920 bytes (16.5 MiB), web build included | Met |
| Cold start to accepting SMTP and HTTP | under 100 ms | p95 15.4 and 15.8 ms on an empty data dir, 13.1 ms on the 100k store (20 starts each) | Met |

More under load, beyond the targets:

- List and search while 20 senders push into the 100k store: p95 33.9 ms over 2,000 HTTP requests, worst query p95 45.7 ms ("word in the last day"). Ingest ran at 847 msgs/s, and peak RSS was 83.4 MiB in that run, with four read connections busy on searches over 100,000 to 150,000 messages.
- Every companion run finished with 0 failed sends, 0 wait errors, 0 MCP protocol failures and no console errors in the browser. The waits and the MCP `wait_for_message` calls never matched workload mail, so they stayed held and checked every burst of new mail, which is their costly case.

How each was measured, with raw numbers:

- Idle RSS, cold start, binary size: `mailroom-workload start --bin <binary> --runs 20`, the same with `--data-dir` on the 100k store, and `stat`. [m11/start.txt](m11/start.txt). Idle RSS grew from 6.3 MiB at milestone 02. `vmmap` shows 5.7 MiB dirty memory; the rest is resident pages of Security and CoreFoundation, which the binary links.
- RSS and ingest: server on an empty data dir, `bun scripts/gate/load.ts --companions` started 3 s before `mailroom-workload send --senders 20 --count 60000 --size 50k --inboxes 4 --watch-pid <pid>`, RSS sampled with `ps` every 200 ms. [m11/ingest-macos.txt](m11/ingest-macos.txt).
- List and search: `mailroom-workload load --count 100000`, then `mailroom-workload query --runs 200` for the store and `bun scripts/gate/load.ts --companions --queries 200` for the same 20 queries over HTTP. [m11/query-100k.txt](m11/query-100k.txt). The store is 2,991 MiB, 30.6 KiB per message (25.4 at milestone 02).
- Wait: `bun scripts/gate/load.ts --companions --probe 1000`. One SMTP session as `probe`; each round starts `GET /api/wait?inbox=probe&since=<previous id>&extract=code`, waits 5 ms, sends one message with a code and times from the 250 after DATA to the read JSON body. Every round returned the code just sent, and none answered before its acknowledgement. [m11/wait.txt](m11/wait.txt).

## The optimization pass

Ingest with companions was 459 to 483 msgs/s over three runs of 60,000 messages, so the pass Mike allowed ran once.

**What the profile showed.** A symbolized `sample` of the writer thread during an ingest with companions ([m11/profile-writer.txt](m11/profile-writer.txt)): 34% of its samples waited on a mutex, almost all of it inside `sqlite3Malloc`. The bundled SQLite keeps memory statistics by default, and then every allocation and free in every connection takes one process-wide mutex. The read connections serving the waits and MCP calls allocate constantly for FTS5 reads, so the writer queued behind them. Without companions the same wait is 0.1%.

**The change.** `.cargo/config.toml` builds the bundled SQLite with `SQLITE_DEFAULT_MEMSTATUS=0`, the setting SQLite's own docs recommend for speed. Mailroom reads no SQLite memory statistics. It is a build flag through `libsqlite3-sys`'s `LIBSQLITE3_FLAGS`, so it needs no `unsafe` code, and it applies to every cargo build in the workspace, CI and release included.

| Same commit, runs alternated | Before | After |
| --- | --- | --- |
| Ingest with companions, msgs/s | 459, 483, 475 | 794, 792, 782 (then 799 and 816 in the wait and probe runs) |
| Writer thread per message, with companions | 1.63 to 1.67 ms | 1.09 to 1.10 ms |
| Server CPU per message, with companions | 5.4 to 5.5 ms | 2.8 ms |
| Ingest bare, msgs/s | 771, 843 | 850, 855 |
| Peak RSS with companions | 57.3 to 58.5 MiB | 56.8 to 58.8 MiB |

**What is left.** Without any clients the writer now needs 1.06 ms per message, which caps ingest at about 940 msgs/s. The milestone 02 build, rebuilt from `9b1bed9` and run back to back on the same machine today, still does 1,023 msgs/s at 0.87 ms per message. So the machine is not the difference; what milestones 05 to 09 added to the commit is:

- The `message_extract` row: the extracted links as JSON, 4,348 bytes per workload message on average, 20 MiB next to 64 MiB of compressed raw mail in a 4,000 message store. More bytes for the log, the checkpoint and every purge.
- Purges delete from three more side tables (extraction, releases, checks).
- FTS5 segment merging is still the largest single cost, 35% of the writer bare.

I stopped there, as agreed. Options are under [open decisions](#open-decisions).

## Linux, static musl

Same commit and flags, built in `rust:1.100-alpine` (`aarch64-unknown-linux-musl`, static, 17,918,560 bytes). For comparison only, the same command in `rust:1.100-slim` built `aarch64-unknown-linux-gnu`. Server and workload ran in one container with the data dir on the container's disk, bare (no companions), three and two runs of 60,000 messages. [m11/ingest-linux.txt](m11/ingest-linux.txt).

| Build | Ingest, msgs/s | Server CPU per message | Peak RSS | Ack p95 | Cold start p95 | Idle RSS |
| --- | --- | --- | --- | --- | --- | --- |
| macOS arm64 (bare) | 850, 855 | 2.06 ms | 41.1 to 43.2 MiB | 60 ms | 15.4 ms | 14.9 MiB |
| Linux glibc, Docker | 714, 705 | 1.92 ms | 43.7 to 45.6 MiB | 58 ms | 56.1 ms | 12.7 MiB |
| Linux musl, Docker (the release build) | 322, 321, 321 | 8.15 to 8.35 ms | 22.8 to 24.2 MiB | 104 ms | 45.0 ms | 8.5 MiB |

musl is clearly slower: 55% below glibc in the same VM (2.2 times the time per message) and 62% below macOS, with four times the CPU per message. glibc in the VM runs at 1.92 ms of CPU per message, like macOS, so Linux itself is not the problem, and the gap to macOS there is the VM's disk and scheduling. musl's allocator returns memory eagerly, which shows as the lowest RSS of the three. Cold start in a container is 45 to 56 ms, still inside 100 ms. Switching the allocator is Mike's call.

## Linux musl with mimalloc

Run on 2026-11-29 on branch `task/w5-mimalloc`, from `0d84f7d`. Mike's decision: keep the static musl archives, use mimalloc as the global allocator on musl targets only, measure again. Same VM and method as [Linux, static musl](#linux-static-musl): Docker on OrbStack, arm64 native, 10 CPUs and 4 GiB, server and workload in one container, data dir on the container's disk, 60,000 messages of 50 KB from 20 senders. Another agent compiled in a sibling worktree during some runs, so the spread is real noise, and the runs alternated. Raw numbers are in [m11/ingest-linux-mimalloc.txt](m11/ingest-linux-mimalloc.txt).

**The change.** `mimalloc` 0.1.52 (libmimalloc-sys 0.1.49, mimalloc 3) under `[target.'cfg(target_env = "musl")'.dependencies]` of the server, and `#[global_allocator]` under the same cfg in `apps/server/src/main.rs`. macOS, Windows and glibc builds do not compile it: `cargo tree -i mimalloc` on the macOS host finds nothing. It builds static with the existing recipe, `musl-tools` and `cargo build --locked --release --target <target>`, because the C compiler is already there for SQLite. The binary grows from 17,918,560 to 18,125,392 bytes (alpine build).

With mimalloc's defaults the ingest doubled but memory did not fit: idle RSS 23 MiB and 147 to 171 MiB peak under 20 senders, with no clients. Two defaults cause it, both changed:

- mimalloc 3 commits its first 1 GiB arena up front when the OS overcommits, which is idle RSS. `.cargo/config.toml` passes `-DMI_DEFAULT_ARENA_EAGER_COMMIT=0` through `CFLAGS_<musl target>`, so it only reaches the musl builds of mimalloc, SQLite and zstd.
- mimalloc 3 holds freed memory for 1,000 ms before it returns it to the OS. `main` sets the purge delay to 0 at startup (`tune_allocator`). The option is not in the `mimalloc` crate, so the code declares `mi_option_set` and uses the option number from the pinned version's header; a version bump needs the number checked.

The `v2` feature (purge delay 10 ms) was tried and is worse: idle RSS 41 MiB.

| Linux arm64 musl, Docker | Before (main) | mimalloc, defaults | mimalloc, tuned (this branch) |
| --- | --- | --- | --- |
| Ingest bare, msgs/s | 319, 329, 326 | 637, 623, 602 | 607, 626, 613 |
| Server CPU per message | 8.15 to 8.28 ms | 1.95 to 2.07 ms | 2.02 to 2.05 ms |
| Peak RSS bare | 23.6 to 23.9 MiB | 146.8 to 171.0 MiB | 42.8 to 43.3 MiB |
| Idle RSS | 9.0 to 9.1 MiB | 22.9 MiB | 11.9 MiB (11.8 to 12.1) |
| Cold start p95 | 38 to 47 ms | 42 to 48 ms | 36 to 60 ms |

With the companions of the gate (a headless Chromium with its event stream, two MCP sessions, ten held waits), run in a Playwright container, against the static binaries:

| Linux arm64 musl, Docker, with companions | Before (main) | mimalloc, tuned |
| --- | --- | --- |
| Ingest, msgs/s | 255 (one run) | 542, 563, 508 (a first run, 525, had its companions' counters read after the server stopped, so only its ingest and RSS count) |
| Server CPU per message | 14.4 ms | 2.88 to 3.10 ms |
| Peak RSS | 37.4 MiB | 59.4, 58.0, 56.3 MiB (57.4 in the first) |
| Companion errors | 0 | 0 waits, 0 MCP failures, 0 console errors |

Against the targets in the [technical briefing](../technical-briefing.md), on Linux arm64 musl in this VM:

| Target | Result |
| --- | --- |
| Idle RSS under 20 MiB | Met, 11.9 MiB (9.1 before) |
| RSS under 20 senders under 60 MiB | Met, 56.3 to 59.4 MiB with companions, 43.3 MiB bare, but with 0.6 MiB of headroom at worst |
| Ingest at least 750 msgs/s with everything connected | Not met in this VM: 508 to 563. macOS measured 782 to 816 with the same clients. Bare, musl with mimalloc does 607 to 626, glibc in this VM did 705 to 714, macOS 850 |

mimalloc closed the allocator gap by 2.5 times, to about 87% of glibc bare, but the Linux VM does not reach 750 msgs/s with the clients connected, and glibc would not either: its bare run is 710. The VM's disk and scheduling cost more than the allocator now; server CPU per message (2.0 ms) matches glibc's 1.92 ms. Whether 750 should hold on Linux, or be measured on a bare-metal host, is Mike's call. The macOS numbers are unaffected: the macOS build does not link mimalloc and no code in it changed.

**Journeys.** `scripts/gate/journeys.sh` against the new static binary in a Playwright noble container (PHP 8.3.6): 22 of 22 pass, same as with the old musl build.

**Builds.** `aarch64-unknown-linux-musl` built in `rust:1.100-alpine` (static, "not a valid dynamic program" under `ldd`) and in `rust:1.100` with `musl-tools`, the release workflow's recipe. `rust:1.100` with `musl-tools` gives a static 17,797,720 byte binary whose idle RSS is 12.0 MiB, so the CFLAGS reach the build there too. `x86_64-unknown-linux-musl` built the same way under `linux/amd64` emulation: static-pie, 20,644,528 bytes, and it starts and answers `/healthz`. No x86_64 timing was taken, since emulation says nothing about speed. No workflow changed, so `actionlint` was not run.

## Journeys

`scripts/gate/journeys.sh <binary>` runs every journey of work item 2 against one binary and prints a line per check: 22 checks in all. [m11/journeys.txt](m11/journeys.txt).

| Journey | What runs | macOS (release build) | Linux arm64 (static musl, Docker) |
| --- | --- | --- | --- |
| First start with no flags | `mailroom serve` with a fresh `HOME`: SMTP greets on 127.0.0.1:1025, HTTP on 127.0.0.1:8025, loopback only, data dir in the per-user dir with mode 700, UI served from the binary, SIGTERM exits 0 | Pass (6 checks) | Pass |
| Laravel-style app as `shop` | Symfony Mailer 7.4.24, the transport Laravel 12's `smtp` mailer uses, with `smtp://shop:secret@127.0.0.1:1025`, sends Laravel's reset password mail. It lands in `shop` with `smtp_username` shop and the reset link as primary link of kind `reset` | Pass (2) | Pass (PHP 8.3.6) |
| Playwright test waits for the reset link | A Playwright spec on the guide's pattern starts `GET /api/wait?inbox=shop&q=to:...&extract=link`, then triggers the app, and gets exactly the sent link, kind `reset`. `mailroom wait --extract link` prints the same link | Pass (2) | Pass |
| An agent reads an OTP over MCP | A JSON-RPC session through `mailroom mcp`: initialize, tools/list, `wait_for_message` with `extract: code` started before the app sends a sign-in code, then `get_code`. Both return the sent code; `get_code` over streamable HTTP too | Pass (2) | Pass |
| Chaos | `PATCH /api/inboxes/flaky` with RCPT 451 at 100%: the app's send as `flaky` fails with 451, a send as `calm` lands, chaos off lets the next `flaky` send land | Pass (3) | Pass |
| Release to a local relay | A second Mailroom is the relay, with `allowed_recipients` and a `[staging]` subject prefix. The release is accepted, the relay stores the sent bytes with only the subject changed, MCP lists `release_message`, a recipient outside the allowlist gets 422 `release_blocked` and nothing reaches the relay | Pass (4) | Pass |
| Ingest and export | `shop` exported as `.eml` files and as mbox, the mbox ingested into `shop-copy`, exported again: byte for byte equal. An offline export from the data dir of the stopped server matches too. No ERROR or panic in any server log | Pass (3) | Pass |

Sendmail mode (`php -r 'mail(...)'` through `mailroom sendmail`) is covered by `apps/server/tests/cli.rs`, which ran in `cargo test --workspace` on macOS.

Windows: not run. The acceptance criterion asks Windows to pass the smoke journeys, and there is no Windows machine, VM or runner here. The release workflow smoke-tests the Windows build once the repo exists ([milestone 10](m10-distribution.md)).

## Browser runs

`apps/web/playwright.config.ts` now has `webkit` (the list and reader journeys, `reader.spec.ts`) and `firefox` (a smoke run: the sidebar on start, new mail in the list, every fixture in the reader) next to `chromium`. `bun run e2e` runs Chromium only, through `--project=chromium` in `package.json`, so CI time stays as it is. The others run on purpose: `bunx playwright test --project=webkit --project=firefox`. `MAILROOM_E2E_BIN=<binary>` runs the journeys against a built binary in place of `cargo run`, which is how they ran against the musl build. [m11/browsers.txt](m11/browsers.txt).

| Project | macOS | Linux, against the musl build |
| --- | --- | --- |
| Chromium, the whole suite | 54 of 54 | 54 of 54 |
| WebKit 27.2, the list and reader journeys | 16 of 17 | 15 of 17: same failure, and the contract search did not run after it in its serial group (it passes on its own on macOS) |
| Firefox 157, smoke | Did not start (see below) | 3 of 3 |

The one WebKit failure is "every fixture renders in the reader with no console errors": WebKit logs "ResizeObserver loop completed with undelivered notifications." 16 to 27 times while the fixtures open. Chromium does not log it in the same test; whether the loop happens there unreported was not checked. Nothing in `apps/web/src` uses a ResizeObserver, so it comes from a dependency (the virtual list's measuring or a reka-ui scroll area). The rendering itself is right; I left the test strict, since filtering the message would hide a layout loop.

Three changes to `e2e/reader.spec.ts` make the journeys valid outside Chromium, none of them loosening a check:

- The palette shortcut is pressed as Cmd under a Mac user agent (the WebKit device profile) and Ctrl otherwise, since the app binds it that way. It was always `Control+k`.
- Playwright grants clipboard permissions in Chromium only, so other engines skip reading the clipboard back and check everything else.
- "Refused to load ... Content Security Policy" counts as a mail frame message. WebKit gives those messages no frame URL, and only mail responses carry a policy.

Firefox on macOS: Playwright's Firefox exits with "Could not find profile folder." for every profile path, also from a bare `firefox.launch()` outside the tests and with another `TMPDIR`. Chromium and WebKit start from the same shell, so I took it for this machine's sandboxed shell and ran the Firefox smoke run on Linux instead.

## Security

The security pass is [m11/security.md](m11/security.md): five findings fixed, six decisions answered by Mike on 2026-11-29 and done.

## Not verified

- Windows, any journey or target.
- Linux x64 performance. The Linux runs are arm64 in a VM, not bare metal; the musl figure compares to glibc in the same VM, not to a native Linux host.
- Firefox on macOS, see above.
- Laravel itself. Symfony Mailer is what Laravel's `smtp` mailer sends with, but no Laravel app, queue or notification class ran.
- Real agent clients (Claude Code, Cursor) over MCP. The agent was a JSON-RPC session written for the journey.
- A signed and notarized binary: cold start on a first Gatekeeper check, and the size after signing.
- An idle machine. One core was taken by another process throughout.
- The companions' waits never matched workload mail, so the cost of many waits returning at once was not measured.

## Open decisions

1. **Ingest under 1,000 msgs/s.** With everything connected it is 782 to 816 msgs/s after the pass, 850 bare. Options, by size:
   - Relax the target for this release. My recommendation: 750 msgs/s with the companions connected, measured as here. 800 messages of 50 KB a second is far past what a developer machine sends, and the remaining levers are structural.
   - Give the search index its own database file and writer thread (milestone 02's first option, changes decision 0003). FTS5 is about 45% of the writer, so this is the one change that could reach 1,000 again. Not built or measured.
   - Cap the text indexed per message (milestone 02's second option). Changes what search finds in very long mail.
   - Slim the `message_extract` row: 4.3 KB of links JSON per message. Compressing it or storing less per link wins back part of the 0.2 ms milestones 05 to 09 added. Smaller gain than the index, no contract change.
2. **What "MB" means in the targets.** Milestone 02 read it as MiB. Then RSS under load is met with 1.2 MiB to spare; in SI megabytes it is over in four of five companion runs. My recommendation: write MiB into the briefing, and treat 1.2 MiB of headroom as a known risk. The four read connections with their caches are most of what the companions add (41 MiB bare, 57 to 59 MiB with companions).
3. **The musl allocator.** Done on 2026-11-29: Mike kept the static musl archives and chose mimalloc on musl targets. Ingest doubled; see [Linux musl with mimalloc](#linux-musl-with-mimalloc).
4. **Keep the SQLite build flag.** `.cargo/config.toml` is new and applies to every build. I recommend keeping it; it is the pass's whole gain.

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | 197 passed, 0 failed, with the new SQLite flag |
| `bun run typecheck`, `bun run lint`, `bun run test` | pass, 28 tests |
| `bun run build && bun run e2e` | 54 passed (Chromium) |
| `bunx playwright test --project=webkit` and `--project=firefox` | see [browser runs](#browser-runs) |
| `scripts/gate/journeys.sh` | 22 of 22 on macOS and on Linux |
| `export-types -- --check` | not run: no wire type or route changed |

## Changes

- `.cargo/config.toml`: new, `LIBSQLITE3_FLAGS = "-DSQLITE_DEFAULT_MEMSTATUS=0"`.
- `apps/web/playwright.config.ts`: the `webkit` and `firefox` projects, `MAILROOM_E2E_BIN`. `apps/web/package.json`: `e2e` runs `--project=chromium`. `apps/web/e2e/reader.spec.ts`: the three changes above.
- `scripts/gate/`: `load.ts` (the companions and probes), `journeys.sh` with `app/` (the Symfony Mailer app and the MCP agent, `composer.json` and lock, PHP 8.2 or newer) and `pw/` (the Playwright journey). `.gitignore`: the app's `vendor/` and the `pw/node_modules` link the script makes.
- `docs/evidence/m11-release-gate.md` and the raw files in `docs/evidence/m11/`.
- No migration, wire type, route, locale key or server code changed.

## Follow-ups

- The WebKit ResizeObserver loop, for the web owner: find which component causes it.
- AGENTS.md's Checks could name the WebKit and Firefox projects and `MAILROOM_E2E_BIN`. Not edited here, it is a shared file.
- The binary grew from 10.9 MB at milestone 10 to 17.3 MB, the idle RSS from 6.3 to 14.9 MiB since milestone 02. Both are inside their targets; nobody has looked at why.
- Playwright's browser install pruned `chromium_headless_shell-1255` from the shared cache in `~/Library/Caches/ms-playwright`. Another project on a different Playwright version downloads it again on its next `playwright install`.
- `mailroom-workload` reads the writer thread's CPU with `ps -M`, which only macOS has, so the Linux runs have no writer figure.
