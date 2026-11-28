# Milestone 06: MCP and CLI

## Outcome

A coding agent connects to Mailroom over MCP, by URL or through `mailroom mcp`, and finds, waits for and reads mail. Shell scripts and PHP's `mail()` use the CLI: sendmail mode, `wait`, `list`, `ingest` and `export`.

## Dependencies and ownership

Requires 05. Integration owns `apps/server/src/mcp` and `apps/server/src/cli`.

## Work

1. Choose the MCP implementation per [0006](../decisions/0006-mcp.md), after checking the current `rmcp` release and its streamable HTTP support.
2. Add `/mcp` with the tools from the [API contract](../contracts/api.md#mcp-tools), sharing services with REST. Add the body caps and text conversion for agents.
3. Add `mailroom mcp` as a stdio bridge to the running server.
4. Add sendmail mode: read a message from stdin, take `-t`, `-f`, `-i` and the recipient arguments, submit it to the running server, and accept `--inbox`. Detect the `sendmail` argv[0].
5. Add `mailroom wait` and `mailroom list` with human output by default and `--json`, and exit codes for a timeout.
6. Add `mailroom ingest` for .eml files, folders and mbox, and `mailroom export` to mbox or a folder, both online through the API or offline with `--data-dir`.

## Acceptance criteria

- An MCP client test drives every tool over HTTP and over the stdio bridge against a live server.
- `php -r 'mail(...)'` with `sendmail_path` pointing at Mailroom lands in the chosen inbox.
- `mailroom wait --inbox shop --extract code` prints just the code and exits 0. A timeout exits non-zero with a message on stderr.
- Exporting an inbox and then ingesting it into another gives the same messages, compared by raw bytes.

## Evidence and handoff

The report goes to `docs/evidence/m06-mcp-and-cli.md`, with the MCP client transcript. 11 runs these in the integrated gate.
