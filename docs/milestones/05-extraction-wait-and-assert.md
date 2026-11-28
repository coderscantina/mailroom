# Milestone 05: Extraction, wait and assert

## Outcome

A test or script waits for the next matching mail and gets its code or link in one call. Every message shows its links and codes in the reader, with one-key copy.

## Dependencies and ownership

Requires 02 and 03. Mail owns extraction in `crates/mail`. Integration owns `wait.rs` and the endpoints. Frontend owns the Links and codes tab.

## Work

1. Build link and code extraction at ingest per the rules settled in 01, and store the results.
2. Add `GET /api/messages/{id}/links` and `/codes`, and the counts and primary flags on the summary.
3. Add `GET /api/wait` with `since`, `count`, `extract` and the timeout, all through the hub, with no polling.
4. Add `POST /api/assert` with the expect forms from 01.
5. Add the Links and codes tab with kind labels, the primary marker, copy buttons, and `c` and `l` in the keyboard map. Add `has:link` and `has:code` to search.
6. Write a short guide page with curl examples and Playwright, Pest and Vitest snippets that call the API directly, in place of helper packages.

## Acceptance criteria

- Extraction matches the corpus expectations for every fixture, with precision and recall reported for codes.
- A wait started before the send returns that message, and a wait started after an older match does not return it.
- The wait p95 from SMTP acknowledgement to response is measured and reported, against the target if Mike adopts it.
- An assert failure reason names what was expected and what was found.

## Evidence and handoff

The report goes to `docs/evidence/m05-extraction-wait-and-assert.md`. 06 wraps these services as MCP tools and CLI commands.
