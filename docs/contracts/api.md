# API contract

This contract owns the client-facing surface: REST resources, the search language, wait and assert, live events and MCP tools. The [mail model](mail-model.md) owns what the data means. The generated OpenAPI document, once milestone 03 adds it, is the exact schema. This file owns the conventions it has to follow. Rules marked "settle in 01" are decided by milestone 01 and written here.

## Conventions

- Everything lives under `/api`. JSON keys are `snake_case`. Times are RFC 3339 in UTC. Ids are ULIDs.
- Lists are cursor-paginated: `?limit=` (default 50, max 500) and `?before=<id>`. The response is `{ items, next_cursor, total }`.
- Errors are `{ error: { code, message, details? } }`. `code` is a stable snake_case string listed in the OpenAPI document.
- Mutations that select many messages take either `ids` or a `query`, never both.
- With a token configured, every request needs `Authorization: Bearer <token>` or the session cookie ([0005](../decisions/0005-network-exposure.md)).

## Resources

The resource set settled in 01. Shapes are in the generated OpenAPI.

| Method and path | Purpose |
| --- | --- |
| `GET /api/info` | Version, ports, data dir, counts, the configured relay (without secrets) |
| `GET /api/inboxes` | Inboxes with total and unread counts |
| `GET, PATCH, DELETE /api/inboxes/{inbox}` | Settings (retention, chaos, plus-address tags, rules), delete with its mail |
| `GET /api/inboxes/{inbox}/messages?q=` | List and search one inbox. `q` uses the search language |
| `GET /api/messages?q=` | Search across inboxes, using `inbox:` in the query |
| `PATCH /api/messages` | Mark read or unread and add or remove tags, by `ids` or `query` |
| `DELETE /api/messages` | Delete by `ids` or `query` |
| `GET, DELETE /api/messages/{id}` | Detail, delete. `{id}` accepts `latest` together with `?inbox=` |
| `GET /api/messages/{id}/raw` | The raw message, `message/rfc822` |
| `GET /api/messages/{id}/html` | The HTML body, rewritten for the sandboxed viewer (cid images inlined, remote images blocked unless `?remote=1`) |
| `GET /api/messages/{id}/parts/{part}` | One part, with `?download=1` for attachments |
| `GET /api/messages/{id}/links`, `/codes` | Extraction results |
| `GET /api/messages/{id}/html-check` | HTML check report |
| `POST /api/messages/{id}/link-check` | Run the link check and return results |
| `POST /api/messages/{id}/release` | Release to the relay |
| `GET /api/tags` | Tags with counts, filterable by inbox |
| `POST /api/messages` | Ingest a raw message (`message/rfc822`) into `?inbox=`, for tests that skip SMTP |
| `GET /api/wait`, `POST /api/assert` | See [wait and assert](#wait-and-assert) |
| `GET /api/events` | SSE, see [live events](#live-events) |
| `GET /api/openapi.json` | The generated document |
| `GET /healthz` | Liveness and storage check, used by `wait` and the bridge |

## Search language

Gmail-like and case-insensitive. Free words and `"quoted phrases"` match subject, addresses, text and HTML text through FTS5. The full grammar, escaping and a test table are settled in 01.

- Fields: `from:`, `to:`, `cc:`, `bcc:`, `subject:`, `inbox:`, `tag:`, `message-id:`, `header:Name=value`.
- Flags: `is:read`, `is:unread`, `has:attachment`, `has:link`, `has:code`, `has:html`.
- Ranges: `after:` and `before:` with a date, a time or a duration such as `10m`, and `larger:` and `smaller:` with sizes such as `500k`.
- Negation with a leading `-`. Terms are joined with AND, and `OR` between terms is supported.
- An invalid query returns `invalid_query` with the position of the error, never an empty result.

## Wait and assert

`GET /api/wait?inbox=&q=&timeout=&since=` holds the request until a message matching `q` arrives in `inbox`, or until the timeout (default 10 s, max 120 s) runs out, then returns 408 `wait_timeout`.

- `since` is a message id or a time. Only messages after it count. Its default is the moment of the request, so a test that sends after calling wait cannot miss its mail and cannot match an old one. `since=0` also matches existing messages.
- `extract=code|link|none` (default none) puts the primary code or link at the top level of the response, so a shell script can use it with one `jq`.
- `count=n` waits for n matching messages.

`POST /api/assert` takes `{ inbox, q, since?, expect }`, where `expect` is one of `count`, `none`, `subject_contains`, `has_link_kind`, `has_code`. It returns `{ pass, reason, matched }`. The exact set of `expect` forms is settled in 01. The idea is one call per test assertion with a readable failure reason, not a general rule engine.

## Live events

SSE at `/api/events?topics=` with the topic and cursor scheme from V1Per ([0007](../decisions/0007-live-events.md)).

- Topics: `inboxes` (created, deleted, counts), `inbox:<name>` (message added, updated, deleted, purged) and `message:<id>` (read, tags, release, check results).
- Events name what changed and carry the summary for `added`. The client re-reads anything else.
- A reconnect with `Last-Event-ID` resumes. A cursor that is too old gets a `resync` event.

## MCP tools

The `/mcp` endpoint (streamable HTTP) and the `mailroom mcp` stdio bridge expose the same tools. Each one maps to a REST call above, and the descriptions are written for agents ([0006](../decisions/0006-mcp.md)).

- `list_inboxes`
- `search_messages(inbox?, query, limit?)`
- `get_message(id, include?: text|html|headers|raw)`
- `wait_for_message(inbox, query?, timeout?, extract?)`
- `get_links(id, kind?)`
- `get_code(id)`
- `delete_messages(inbox, query?)`
- `release_message(id, to?)`, which is listed only when a relay is configured

The final names and the text limits for bodies returned to agents are settled in 01.
