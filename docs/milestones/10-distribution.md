# Milestone 10: Distribution

## Outcome

A tagged release produces signed and notarized macOS archives, Linux and Windows archives on GitHub, and an updated Homebrew formula, from one `release.sh` run. The repo carries the Coder's Cantina community files and CI.

## Dependencies and ownership

Requires 02 and 03. The repo has no GitHub remote yet (Mike, 2026-11-29), so this milestone builds everything and verifies it locally. The first real tagged release, signing and notarization, and the tap update wait until Mike creates the repo. Integration owns `scripts/release.sh`, `.github/` and the community files.

## Work

1. Add the community file set mirrored from the b10cks CMS repo: README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, CHANGELOG, `.editorconfig`, and the `.github` templates and dependabot.
2. Add CI copied from the siblings, with SHA-pinned actions: Rust fmt, clippy, test and drift check, the web typecheck, lint, test and e2e, and a binary size gate.
3. Port `release.sh` for CalVer, the gitmoji changelog and the `vYY.M.D-<sha>` tag, with `--dry-run`.
4. Add a release workflow: validate the tag, wait for CI, build the web app once, build the five targets, sign and notarize on macOS with the org secrets Kessel uses, smoke-test each binary by starting it and sending one message, and attach the archives and checksums.
5. Update the formula in `homebrew-tap` from the workflow.

## Acceptance criteria

- `release.sh --dry-run` prints the version, the changelog section and the tag without changing anything.
- Local builds for macOS arm64 and x64 and Linux x64 and arm64 pass the smoke test. Windows x64 is built in CI once the repo exists.
- The workflows pass `actionlint`, and run under `act` where it can run them.
- The formula installs a locally built archive with `brew install --formula ./mailroom.rb`.
- Unverified until the repo exists: the tagged release run, signing and notarization, and the tap update. The report lists them.
- The macOS arm64 binary is under 25 MB.

## Evidence and handoff

The report goes to `docs/evidence/m10-distribution.md`. The first public release waits for 11 and for Mike's go.
