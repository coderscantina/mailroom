# Milestone 10: distribution

Task branch `task/w4-m10`, from main at `1931cee`, on 2026-11-29. Machine: Apple M1 Pro, macOS 27.2.1, Rust 1.100.0 (from `rust-toolchain.toml`), Bun 1.4.5, Docker 29.8.2 on OrbStack, actionlint 1.7.12, shellcheck 0.11.0, act 0.2.99, Homebrew 7.0.17.

There is no GitHub remote yet, so everything here ran locally. The tagged release run, signing, notarization and the tap update wait until Mike creates `coderscantina/mailroom`.

## What was added

| Path | What it does |
| --- | --- |
| `LICENSE`, `README.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `CHANGELOG.md`, `.editorconfig` | MIT license and the community file set, adapted from V1Per's copy of the b10cks CMS set. The README has marked spots for the logo and the milestone 11 screenshots. |
| `.github/ISSUE_TEMPLATE/*`, `.github/pull_request_template.md`, `.github/dependabot.yml`, `.github/repo-metadata.md` | Issue and PR templates, weekly Dependabot for cargo, bun and actions, and the repo settings and secrets to apply once the repo exists. |
| `scripts/release.sh` | V1Per's release flow: CalVer `YY.M.D` in `Cargo.toml` and `apps/web/package.json`, `export-types`, a gitmoji CHANGELOG section, a `🔖 release` commit, a `vYY.M.D-<sha>` tag and an atomic push. `--dry-run` changes nothing. |
| `.github/workflows/ci.yml` | Rust fmt, clippy, tests and the export drift check; web typecheck, lint, test, build and e2e; the binary size gate with a smoke test on macOS arm64. |
| `.github/workflows/release.yml` | Tag check, wait for CI, one web build, five native target builds, signing and notarization on macOS, a smoke test per binary, archives with `.sha256` files on one GitHub release, and the Homebrew formula commit. |
| `scripts/smoke.sh` | Starts a binary on a throwaway data dir, sends one message over SMTP with curl, waits for its code with `GET /api/wait` and stops the server. |
| `scripts/package.sh` | Packs the binary, LICENSE and README into `dist/mailroom-<release>-<target>.tar.gz` (`.zip` for Windows) and writes the `.sha256`. |
| `scripts/homebrew-formula.sh` | Prints `Formula/mailroom.rb` from the `.sha256` files: four platform archives, the `mailroom-sendmail` symlink, a `brew services` block and a `--version` test. |

Every action is pinned by commit SHA. Each SHA was checked against its tag with `gh api repos/<repo>/commits/<tag>` on 2026-11-29: checkout v7.0.1, rust-cache v2.9.3, upload-artifact v7.0.2, download-artifact v8.0.2, setup-bun v2.2.0, cache v6.1.0, action-gh-release v3.0.3.

## Linux targets: static musl

Decision 0008 left gnu or musl to this milestone. The Linux archives are static musl (`x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`). TLS is rustls with ring, so there is no OpenSSL to link, and the static binaries are 11.3 and 12.9 MB, inside the budget. They run on any distribution; both passed the smoke test on Alpine 3.22, which has no glibc.

## Acceptance criteria

| Criterion | Result | Evidence |
| --- | --- | --- |
| `release.sh --dry-run` prints the version, the changelog section and the tag without changing anything | Pass | It printed `version: 26.11.29`, `tag: v26.11.29-<short release commit>`, `since: the first commit` and the section grouped into Features, Fixes, Performance, Interface and Other changes. `git status` was unchanged. The short commit is the release commit's, which only exists once the release runs, so the dry run names it as a placeholder. |
| The full release path | Pass | In a throwaway clone with a local bare repo as `origin`: `release.sh` set `26.11.29` in `Cargo.toml`, `apps/web/package.json` and `crates/api/openapi.json`, updated `Cargo.lock`, inserted the section below the CHANGELOG introduction, committed `🔖 release 26.11.29`, tagged `v26.11.29-81c7272` and pushed main and the tag. The workflow's tag check step, run on that clone, accepted `v26.11.29-81c7272` and wrote the notes, and rejected `v26.11.29-3c7bf2b` (wrong commit) and `v26.11.28-81c7272` (wrong version). |
| Local builds for macOS arm64 and x64 and Linux x64 and arm64 pass the smoke test | Pass for three, one built only | `cargo build --locked --release --target <target>` with the web build embedded. macOS arm64 passed `scripts/smoke.sh` on this machine. Linux arm64 (native) and Linux x64 (emulated `linux/amd64`) were built in `rust:1.100` containers with `musl-tools`, the CI recipe, and passed `scripts/smoke.sh` in Alpine containers. macOS x64 built (Mach-O x86_64, 11.7 MB) but did not run: Rosetta is not installed on this machine. In CI the release workflow runs it under `arch -x86_64` on `macos-latest`. |
| Windows x64 is built in CI once the repo exists | Not run | The workflow builds `x86_64-pc-windows-msvc` on `windows-latest`, smoke-tests it in Git Bash and packs a zip. |
| The workflows pass `actionlint`, and run under `act` where it can run them | Pass | `actionlint` found 0 errors in `ci.yml` and `release.yml`, with its shellcheck pass on every `run` block. `shellcheck scripts/*.sh` is clean. Under act with `ghcr.io/catthehacker/ubuntu:rust-24.04` (arm64): the CI `rust` job passed (fmt, clippy, tests, drift check), and the `web` job passed (typecheck, lint, 13 unit tests, build, Chromium install, 36 e2e journeys, with `MAILROOM_E2E_PORT_OFFSET=600`). The CI `size` job and every release job need macOS or Windows runners, secrets or a GitHub API, which act cannot provide. |
| The formula installs a locally built archive | Pass, through a local tap | `scripts/homebrew-formula.sh 0.0.0-1931cee dist "file://$PWD/dist"` wrote the formula. Homebrew 7 no longer loads a formula from a path: `brew install --formula ./mailroom.rb` answers "No available formula with the name mailroom". So it went into a temporary tap (`brew tap-new --no-git`), and `brew install`, `brew test`, `brew style` (no offenses) and `brew audit --strict` (exit 0) passed. The installed `mailroom` passed the smoke test, and `mailroom-sendmail` was linked. `brew services start` started it (with spare ports patched into the tap copy), `/healthz` answered, and `brew services stop` ended it with "shutting down" in the log. The tap, the install and the log were removed afterwards. |
| The macOS arm64 binary is under 25 MB | Pass | 10,933,504 bytes (10.4 MiB), web build included. CI fails the size job over 25,000,000 bytes. |

## Sizes

| Target | Binary | Archive |
| --- | --- | --- |
| aarch64-apple-darwin | 10,933,504 | 5.2 MB |
| x86_64-apple-darwin | 11,699,072 | 5.5 MB |
| aarch64-unknown-linux-musl | 11,295,976 | 5.5 MB |
| x86_64-unknown-linux-musl | 12,889,264 | 5.5 MB |

Release profile from `Cargo.toml`: fat LTO, one codegen unit, stripped, opt-level 3. Web build 1.7 MB with its `.br` and `.gz` files.

## Checks

- `cargo fmt --all --check`: pass.
- `cargo clippy --workspace --all-targets -- -D warnings`: pass.
- `cargo test --workspace`: pass, no failures.
- `actionlint`: 0 errors. `shellcheck scripts/*.sh`: clean.
- The README quick start, run as written against the arm64 release binary on spare ports: the curl SMTP send was stored in `shop`, and the `wait` call printed `424242`. SIGTERM stopped the server with exit 0.

## Unverified until the repo exists

- A tagged release run end to end, including the CI wait with `gh run watch`.
- Signing and notarization: the keychain import, `codesign --options runtime`, and `notarytool submit` with the org secrets. No secrets were used locally.
- The Windows x64 build, its smoke test in Git Bash and its zip.
- The macOS x64 smoke test under Rosetta on `macos-latest`. If the runner image has no Rosetta, the step fails, and the fix is `softwareupdate --install-rosetta --agree-to-license` before it, or an Intel runner.
- The draft-or-published decision, the GitHub release with its assets, and the formula commit to `homebrew-tap` with `HOMEBREW_TAP_TOKEN`.
- The CI size job on `macos-latest` (the same build and gate passed locally).
- Gatekeeper on a downloaded, notarized archive.
