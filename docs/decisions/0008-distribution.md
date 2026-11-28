# 0008: GitHub releases and Homebrew, MIT, CalVer

Status: Adopted by Mike on 2026-11-28.

## Problem

Developers install Mailroom on macOS and Linux laptops and in CI runners. The siblings ship Docker images to ghcr.

## Constraints

- Mike chose Homebrew and GitHub release binaries. Docker and crates.io are out of the first release.
- MIT, like Mailpit, so companies can use it without license review.
- macOS signing and notarization reuse the Coder's Cantina org secrets Kessel uses.

## Choice

- Release archives for macOS arm64 and x64 (signed and notarized), Linux x64 and arm64 (static musl if the size and TLS budget allows, settled in 10), and Windows x64.
- A Homebrew formula in `homebrew-tap`, updated by the release workflow, that also links `sendmail` as an optional `mailroom-sendmail`.
- CalVer `YY.M.D` with V1Per's `release.sh` flow: a gitmoji changelog, a `vYY.M.D-<sha>` tag, and a release workflow that waits for CI.
- MIT, copyright Coder's Cantina, with the community file set from the b10cks CMS repo.

## Rejected alternatives

- A Docker image: not wanted for the first release, and it can be added later without changing the binary.
- crates.io: the embedded web build makes the crate heavy and the release flow longer.

## Consequences

- CI needs macOS, Linux and Windows runners for release builds, and a cross-platform smoke test that starts the binary and sends one message.
- Windows has no sendmail mode symlink. `mailroom sendmail` works everywhere.

## Affected contracts

[Technical briefing](../technical-briefing.md#release), milestone [10](../milestones/10-distribution.md).
