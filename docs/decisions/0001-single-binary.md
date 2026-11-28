# 0001: One binary with the web build embedded

Status: Adopted by Mike on 2026-11-28.

## Problem

Holocron and V1Per serve `apps/web/dist` from a directory next to the executable. Mailroom is installed with Homebrew or a downloaded archive on every developer's machine, and a second directory to keep in sync makes that fragile.

## Constraints

- Distribution through Homebrew and GitHub archives, with no Docker image ([0008](0008-distribution.md)).
- Binary under 25 MB and cold start under 100 ms ([targets](../technical-briefing.md#targets)).
- Frontend work still needs Vite's dev server against a running backend.

## Choice

- The release build embeds `apps/web/dist` with `rust-embed`, precompressed with brotli and gzip at build time. The server picks the encoding by `Accept-Encoding`, and assets have hashed names and long cache headers.
- `--web-dir` (`MAILROOM_WEB_DIR`) serves a directory in place of the embedded build, for Vite work and e2e against a fresh build.
- Client routes fall back to `index.html`. Unknown `/api` paths return a JSON 404.

## Rejected alternatives

- Serve a directory like the siblings: the install becomes an archive with a folder, and Homebrew and sendmail symlinks get harder.
- Build the web app in `build.rs`: it would need bun on every Rust build, CI job and agent worktree.

## Consequences

- The release pipeline builds the web app before `cargo build --release`. Plain `cargo build` without a dist embeds a placeholder page that says how to build the UI.
- The embedded assets count toward the binary size budget.

## Affected contracts

[Technical briefing](../technical-briefing.md#architecture), milestones [03](../milestones/03-web-shell-and-api-export.md) and [10](../milestones/10-distribution.md).
