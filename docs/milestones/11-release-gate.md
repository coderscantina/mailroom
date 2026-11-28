# Milestone 11: Integrated release gate

## Outcome

Mailroom meets every target in the briefing with everything running at once, the documented journeys pass end to end, and Mike has what he needs to decide on the first public release.

## Dependencies and ownership

Requires 01 through 10. Integration owns the gate, and every owner fixes what it finds in their modules.

## Work

1. Run the full target set on the reference machine with a release build. Run the workload with the UI open on SSE, two MCP sessions and ten concurrent waits.
2. Run the e2e journeys: first start with no flags, a Laravel-style app sending with SMTP user `shop`, a Playwright test waiting for a reset link, an agent reading an OTP over MCP, chaos, release to a local relay, and ingest and export.
3. Run a security pass: the default bind, the token rule, Host and Origin checks, the HTML sandbox, secrets absent from logs, the API and SQLite, and no outbound requests without a user action.
4. Write the user guide under `docs/guide/`: install, app setup snippets per framework, the search language, wait and assert, MCP setup for common agents, and config reference.
5. Take dark README screenshots from the demo seed, and record a short demo GIF for the README: an app sends mail, the wait call returns the code, and an agent reads it over MCP.

## Acceptance criteria

- Every target in the [briefing](../technical-briefing.md#targets) is met, or has Mike's written relaxation.
- Every journey passes on macOS and Linux. Windows passes the smoke journeys.
- The security pass finds nothing open.
- The guide covers every CLI command, flag and env var, and a test checks it against `--help`.

## Evidence and handoff

The report goes to `docs/evidence/m11-release-gate.md`. Mike decides on the first public release.
