# Milestone 03: Web shell and API export

## Outcome

The Vue app runs inside the binary with the Holocron frame, the three-pane skeleton, the theme, the shortcuts and the command palette. Wire types flow from Rust into TypeScript and OpenAPI with a drift check. SSE is wired end to end.

## Dependencies and ownership

Requires 01. Frontend owns `apps/web`. Integration owns `crates/api`, the `export-types` bin, `apps/server/src/http` and `events.rs`.

## Work

1. Build `crates/api` with utoipa ([0002](../decisions/0002-rest-api.md)): wire types, error codes, `export-types` writing `apps/web/src/generated/*.ts` and `crates/api/openapi.json`, and `--check`.
2. Build the HTTP router: `/api/info`, `/api/inboxes`, `/healthz`, `/api/openapi.json`, the token rule and Host and Origin checks from [0005](../decisions/0005-network-exposure.md), and request limits.
3. Embed the web build per [0001](../decisions/0001-single-binary.md), with `--web-dir` and the placeholder page.
4. Build SSE per [0007](../decisions/0007-live-events.md): the hub, the per-topic ring, `inboxes` and `inbox:<name>` topics, and resume.
5. Scaffold `apps/web` from Holocron, and port the shell and three-pane components from the approved prototype in `prototypes/inbox`: Vite, Tailwind 4, Kit components, tokens and the gray ramp, accent presets, the color mode, vue-i18n with en and de and a parity test, Vue Query, the typed client, the live adapter, the shortcut registry, the help dialog, the command palette, oxlint, vitest and Playwright with axe.
6. Build the three-pane layout with the sidebar listing inboxes and live unread counts, empty list and reader panes, resizable widths kept in browser storage, and the narrow-width behavior from [design.md](../design.md#layout).

## Acceptance criteria

- `export-types --check` passes, and changing a wire type without regenerating fails it.
- The release binary serves the UI with no files next to it, and with brotli for browsers that ask.
- Sending a message over SMTP updates the sidebar count live without a reload.
- A non-loopback bind without a token refuses to start. With a token, the UI asks for it and the API refuses requests without it.
- The shell passes axe in dark and light and has no horizontal overflow at the four widths, with screenshots in the evidence.

## Evidence and handoff

The report goes to `docs/evidence/m03-web-shell-and-api-export.md`, with screenshots in `docs/evidence/m03/`. 04 fills the panes, 10 packages the embedded build.
