# Mailroom agent guide

Mailroom is a local mail-testing server in Rust with an embedded Vue UI, for developers and coding agents. It captures the mail your apps send over SMTP, sorts it into project inboxes, and lets tests, scripts and agents wait for a message and pull out its links and codes. It does Mailpit's job in its own way and is not API-compatible with it.

## Start here

Read [docs/STATUS.md](docs/STATUS.md), then [docs/README.md](docs/README.md) and follow its reading order. The technical briefing owns scope, the milestone index owns sequence and open decisions, the development workflow owns how you take, change and hand back work, and [docs/design.md](docs/design.md) owns the visual rules.

## Rules that apply to every task

- Work from an assigned milestone or brief. Before editing, state the files you own, the interface you consume, the behavior you add and the check that proves it.
- Stay inside your file ownership. Changes to shared files (API types and OpenAPI, migrations, tokens, locale catalogs) go to their owner as a request.
- Never edit generated files by hand. Once milestone 03 adds it, regenerate them with the `export-types` command.
- Scope changes, relaxed targets and anything touching privacy, network exposure or secrets go to Mike. Routine choices inside the contract are yours. A decision record says Adopted only after Mike answered.
- A subagent in its own worktree commits its checked task to its task branch. Everything else waits until Mike asks for a commit.
- Hand back with the [completion report](docs/development-workflow.md#completion-report) and update `docs/STATUS.md`.

## Checks

Run the checks for the paths you changed:

- Rust, from the repo root: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`. `cargo run -p mailroom-server -- serve --data-dir <dir>` starts the server; ctrl-c stops it.
- Web (`apps/web`, after `bun install`): `bun run typecheck`, `bun run lint`, `bun run test`, then `bun run build && bun run e2e`. The journeys start two servers with cargo on HTTP 8131 and 8132 and SMTP 1131 and 1132; `MAILROOM_E2E_PORT_OFFSET=<n>` shifts all four, so parallel worktrees each pick their own. After changing a wire type or a route, run `cargo run -p mailroom-server --bin export-types` from the repo root; `-- --check` fails on drift. `--web-dir apps/web/dist` serves a fresh build without rebuilding the binary.

Documentation names a command only after the code adds it.

## Demo

1. Build the web app once: `cd apps/web && bun install && bun run build`.
2. Start the server on a throwaway data dir, from the repo root: `cargo run -p mailroom-server -- serve --data-dir /tmp/mailroom-demo --web-dir apps/web/dist`. SMTP listens on 127.0.0.1:1025 and the UI on http://127.0.0.1:8025. Pick other ports with `--smtp-bind` and `--http-bind` when Mailpit or another Mailroom holds these.
3. Seed it: `bun scripts/demo-seed.ts`, or with other ports `bun scripts/demo-seed.ts --smtp 127.0.0.1:1141 --http http://127.0.0.1:8141`. It sends eight messages over SMTP to three inboxes, picked by the AUTH username: `shop` (password reset, receipt with a PDF, newsletter with inline and remote images and a link to a `.invalid` host), `auth` (sign-in code, German sign-in code, email verification) and `reports` (CSV, PNG and calendar attachments, a plain-text cron mail). Then it marks three of them read.
4. Ctrl-c stops the server. Delete the data dir to start over; seeding twice sends the mail twice.

All demo mail arrives "Today": SMTP has no way to backdate `received_at`.

## Gotchas

- `rust-toolchain.toml` pins Rust 1.100.0 with rustfmt and clippy. `mail-parser` 1.0 needs 1.98 or newer, so an older default toolchain fails to build it.
- Each worktree uses its own `CARGO_TARGET_DIR`. V1Per shared one, filled the disk and mixed builds between branches on 2026-11-11.
- The defaults are SMTP on 1025 and HTTP on 8025, the same ports Mailpit uses. A running Mailpit makes startup fail with "address in use".

## Writing

Plain words, sentence case headings, straight quotes, no em dashes. Gitmoji commits with a lowercase plain-language subject, for example `✨ wait for the next mail that matches a query`.
