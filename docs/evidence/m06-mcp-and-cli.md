# Milestone 06: MCP and CLI

Built on 2026-11-29 on branch `task/w4-m06`, from `1931cee`.

## MCP implementation

Checked on crates.io on 2026-11-29: `rmcp` 3.12.0, released 2026-11-26, is the current release. Its `transport-streamable-http-server` feature has `StreamableHttpService`, a tower service that mounts at `/mcp` with `route_service`. It speaks the protocol versions 2025-03-26 through 2026-07-28. So decision 0006 is settled on the official SDK, as the briefing planned, with these settings:

- **Stateless with JSON answers** (`legacy_session_mode: false`, `json_response: true`). No session state on the server, and each request gets one `application/json` answer, which keeps the stdio bridge a plain relay.
- **rmcp's own host check is off** (`disable_allowed_hosts`). Its default allows only loopback hosts. Mailroom's access guard already checks the token, `Host` and `Origin` on `/mcp` like on `/api`, so the guard stays the only rule ([0005](../decisions/0005-network-exposure.md)).
- **No `chrono`**: the workspace pin turns rmcp's default features off, since its README flags `chrono` for RUSTSEC-2026-0543.
- `schemars` 1.2.3, the version rmcp uses, derives the input and output schemas. Every tool lists an `outputSchema`.

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| An MCP client test drives every tool over HTTP and over the stdio bridge against a live server | `apps/server/tests/mcp.rs` starts `mailroom serve` as a process and drives all seven tools with rmcp's own client: "every_tool_works_over_streamable_http" uses the `initialize` handshake, "every_tool_works_over_the_stdio_bridge" spawns `mailroom mcp --url` and uses the stateless 2026-07-28 protocol. Both cover a wait started before the send, HTML converted to text, body caps with the truncation note, links, codes, deletes and three tool errors. By hand: the [transcript](#mcp-transcript) through the bridge with a token. |
| `php -r 'mail(...)'` with `sendmail_path` pointing at Mailroom lands in the chosen inbox | `apps/server/tests/cli.rs` "php_mail_lands_in_the_chosen_inbox": PHP 8.5.13 with `sendmail_path="mailroom sendmail --url ... --inbox shop -t -i"`. The message is in `shop`, its lone `.` line kept by `-i`, its code extracted. The test skips with a note on a machine without `php`. |
| `mailroom wait --inbox shop --extract code` prints just the code and exits 0. A timeout exits non-zero with a message on stderr | `apps/server/tests/cli.rs` "wait_prints_just_the_code_and_a_timeout_exits_non_zero": stdout is exactly `482913\n`, exit 0. A timeout exits 124 with an empty stdout and `0 of 1 matching messages arrived within 300 ms` on stderr. |
| Exporting an inbox and then ingesting it into another gives the same messages, compared by raw bytes | `apps/server/tests/cli.rs` "exporting_an_inbox_and_ingesting_it_elsewhere_keeps_the_raw_bytes": three messages (CRLF, a body line starting `From `, one already quoted `>From`, LF line endings) go out as mbox and into another inbox through the server, then out as a folder, offline into a new data dir and offline out again. All three compare equal byte for byte both times. |

## What was built

- **MCP at `/mcp`** (`apps/server/src/mcp/mod.rs`): `list_inboxes`, `search_messages`, `get_message`, `wait_for_message`, `get_links`, `get_code` and `delete_messages`, with the contract's names, parameters, defaults and descriptions. They call the same store reads, `wait::wait` and the store delete with its live events as REST. Failures an agent can act on (unknown id, empty inbox, bad query, a timeout, a limit) are tool results with `isError` and a next step, such as "call again with since: '2m'".
- **Body caps and text** (`apps/server/src/mcp/text.rs`): HTML to text by the contract's rules, the 16,000 character default, the cut at the last line break in the final 200 characters with the `[truncated: N more characters ...]` note, headers capped at 100 and 1,000 characters each.
- **`mailroom mcp`** (`apps/server/src/cli/bridge.rs`): one POST per stdin line, every answer line to stdout, requests side by side, `notifications/cancelled` drops the matching request so the server ends its wait. It carries `MCP-Protocol-Version` from `initialize` or a request's `_meta`, and the `Mcp-Method` and `Mcp-Name` headers 2026-07-28 requires. HTTP and connection failures come back as JSON-RPC errors, so the agent sees why.
- **Sendmail mode** (`apps/server/src/cli/sendmail.rs`): `mailroom sendmail` or the binary called `sendmail`. Takes `-t`, `-i`/`-oi`, `-f`/`-r`, recipients, `--inbox`, `--url` and `--token-file`, accepts and ignores `-o*`, `-B*`, `-F` and `-bm`. Without `-i` a line with a single dot ends the message. Exits 64 on a usage error and 75 when the server is unreachable or refuses, as sendmail callers expect.
- **`mailroom wait`** and **`mailroom list`** (`apps/server/src/cli/mod.rs`): one line per message by default, `--json` prints the API's JSON. `wait --extract code|link` prints only the value. `wait` exits 124 on a timeout, like `timeout(1)`, and 1 on other errors.
- **`mailroom ingest`** and **`mailroom export`**: .eml files, folders of .eml files sorted by name, and mbox (mboxrd, recognized by its first `From ` line). Export writes an inbox oldest first as one mbox or one `<id>.eml` per message. Both go through the server by default, or open a data dir with `--data-dir`.
- **Client settings**: `--url` (`MAILROOM_URL`, default `http://127.0.0.1:8025`) and `--token-file` (`MAILROOM_TOKEN_FILE`), else `MAILROOM_TOKEN`, as the bearer token.

## MCP transcript

`mailroom serve` with `MAILROOM_TOKEN_FILE` on ports 1201 and 8201, one message sent with `mailroom sendmail --inbox auth -t`, then these lines piped into `MAILROOM_TOKEN_FILE=... mailroom mcp --url http://127.0.0.1:8201`. Answers arrive as they finish, so `get_code` comes back before the others. Long JSON is cut with `...`.

```text
> {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"transcript","version":"1"}}}
> {"jsonrpc":"2.0","method":"notifications/initialized"}
> {"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_inboxes","arguments":{}}}
> {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"wait_for_message","arguments":{"inbox":"auth","since":"2m","extract":"code"}}}
> {"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"get_message","arguments":{"id":"latest","inbox":"auth","max_chars":40}}}
> {"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_code","arguments":{"id":"01JDXK3M8Q2V7T5R9W4Y6Z0ABC"}}}
< {"id":1,"jsonrpc":"2.0","result":{"capabilities":{"tools":{}},"instructions":"Mailroom captures the email that apps on this machine send. ...","protocolVersion":"2025-06-18","serverInfo":{"name":"mailroom","version":"0.0.0"}}}
< {"id":5,"jsonrpc":"2.0","result":{"content":[{"text":"No email with id \"01JDXK3M8Q2V7T5R9W4Y6Z0ABC\". It may have been deleted. Call search_messages to find one.","type":"text"}],"isError":true}}
< {"id":2,"jsonrpc":"2.0","result":{"content":[...],"isError":false,"structuredContent":{"inboxes":[{"latest_at":"2026-11-29T10:42:35.061Z","name":"auth","total":1,"unread":1}]}}}
< {"id":3,"jsonrpc":"2.0","result":{"content":[...],"isError":false,"structuredContent":{"code":"482913","link":"https://shop.test/magic/abcdefghijklmnop","message":{"from":"Shop <noreply@shop.test>","id":"01M8KECHDNTVDTWXJKPDQTAWGT","inbox":"auth","primary_code":"482913",...}}}}
< {"id":4,"jsonrpc":"2.0","result":{"content":[...],"isError":false,"structuredContent":{"codes":[{"confidence":"high","value":"482913"}],"links":[{"kind":"magic","primary":true,"text":"","url":"https://shop.test/magic/abcdefghijklmnop"}],"text":"Your code is 482913.\n[truncated: 50 more characters. Call get_message with a higher max_chars or fetch /api/messages/01M8KECHDNTVDTWXJKPDQTAWGT/raw]","text_source":"plain","truncated":["text"],...}}}
```

The same bridge without the token, and against a port nothing listens on:

```text
< {"error":{"code":-32000,"message":"Mailroom: This Mailroom needs its access token: send Authorization: Bearer <token>, or sign in through the UI."},"id":1,"jsonrpc":"2.0"}
< {"error":{"code":-32000,"message":"cannot reach Mailroom at http://127.0.0.1:8299: Connection refused (os error 61). Start it with `mailroom serve`, or pass --url"},"id":1,"jsonrpc":"2.0"}
```

`curl` to `/mcp` without the bearer token gets 401 from the access guard.

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | 133 passed. New: `apps/server/tests/mcp.rs` (2), `apps/server/tests/cli.rs` (5), unit tests in `mcp/text.rs` (2), `cli/mbox.rs` (1) and `cli/sendmail.rs` (1) |
| `export-types -- --check` | pass, 50 files, unchanged |
| Web checks | not run: nothing under `apps/web` changed |

## Changes to shared files

- `Cargo.toml`: the `rmcp` pin turns its default features off and names `base64`, `server`, `macros` and `transport-streamable-http-server`.
- `apps/server/Cargo.toml`: `rmcp`, `schemars`, `html-escape`, `hyper`, `hyper-util` and `http-body-util` as dependencies, tokio's `io-std`, and rmcp's client and child-process transports for the tests only. The HTTP client is hyper, which axum already brings, so the binary gains no new HTTP stack.
- `apps/server/src/http/mod.rs`: mounts `/mcp`. `/mcp` is not in the OpenAPI document, which describes `/api`.
- `apps/server/src/ingest.rs`: `envelope`, the envelope of mail without SMTP, moved out of `POST /api/messages` so `ingest --data-dir` builds the same one.
- `apps/server/src/config.rs`: the client subcommands. `apps/server/src/http/access.rs` and the tests in `apps/server/tests/{common/mod.rs,http.rs,messages.rs}` match `Command::Serve` with `let ... else`, since `Command` now has more variants.
- No migration, no wire type, no locale key.

## Deviations and open points

- `release_message` is not listed: there is no relay yet. Milestone 08 adds it, listed only with a relay as the contract says.
- The `text` body has its CRLF line breaks turned into LF for agents. The contract does not say; `raw` keeps the bytes.
- The MCP tools take no `tz`: dates in `query` are UTC. The contract's tool table has none either.
- mbox: a message that does not end in a line break gets one, since mboxrd cannot tell. Every SMTP message ends in one.
- `ingest --data-dir` against a data dir a running server uses works, through SQLite's busy timeout, but the running server's live views and waits do not see the new mail. The help says to stop the server first.
- Sendmail mode keeps the `Bcc` header in the stored message, so it shows in Mailroom. Real sendmail removes it with `-t`.
- `--url` takes `http://` only. Mailroom serves no TLS.
- On stdin closing, `mailroom mcp` lets running requests answer before it exits, at most the 120 s of a wait. A client that wants out sooner ends the process, as the MCP stdio shutdown sequence does.

## Not verified

- Real agent clients (Claude Code, Cursor, Codex) against `/mcp` and `mailroom mcp`. rmcp's client and a hand-written JSON-RPC session were the clients.
- A non-ASCII tool, prompt or resource name through the bridge, which would need `Mcp-Name` in its Base64 form. Mailroom has none.
- The release binary's size with rmcp in it, against the 25 MB budget. Milestone 10 or 11 measures it.
- Sendmail mode on Windows: the argv[0] test uses a Unix symlink.

## For milestone 11

- Run `apps/server/tests/mcp.rs` and `cli.rs` in the integrated gate. The wait latency with an MCP client connected can reuse the `wait_for_message` call from the transcript.
- `docs/guide/testing.md` does not show `mailroom wait`, sendmail mode or the MCP setup yet.
