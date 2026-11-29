# Milestone 11: security pass

Run on 2026-11-29 on branch `task/w5-security`, from `aaaee93`. Machine: Apple M1 Pro, macOS 27.2, Rust 1.100.0, Bun 1.4.5, Playwright 1.64.1 with Chromium. This is work item 3 of [milestone 11](../../milestones/11-release-gate.md), checked against the briefing's [security and privacy](../../technical-briefing.md#security-and-privacy) section and decisions [0005](../../decisions/0005-network-exposure.md) and [0006](../../decisions/0006-mcp.md).

## Result

Five findings, all fixed on this branch. Six open decisions for Mike, all answered on 2026-11-29 (see below), none of them a break of a rule the briefing states. The acceptance criterion "the security pass finds nothing open" holds for what the briefing promises. The open decisions are about rules it does not have yet.

| Severity | Finding | State |
| --- | --- | --- |
| Medium | A web page can post to the SMTP port and its body runs as SMTP commands | Fixed in `fa05e98` |
| Low | No limit on wrong SMTP logins in one session | Fixed in `fa05e98` |
| Low | The 4,096 byte line limit let lines of about 8 KB through | Fixed in `fa05e98` |
| Low | A relay that stays silent holds a release open for good | Fixed in `b929582` |
| Low | `[::1].evil.test` passed the Host check | Fixed in `bc72c82` |

## The seven items

### 1. Default bind and the token at startup

| Check | Result |
| --- | --- |
| `config::tests::serve_defaults_match_the_briefing` (existing): the parsed defaults are `127.0.0.1:1025` and `127.0.0.1:8025` | pass |
| `http::access::tests::a_public_bind_needs_a_token` (existing): the rule itself | pass |
| New, `apps/server/tests/security.rs` "a_bind_other_machines_can_reach_refuses_to_start_without_a_token": the real binary with `--http-bind 0.0.0.0:0`, `--http-bind [::]:0`, `--smtp-bind 0.0.0.0:0`, the address from `MAILROOM_HTTP_BIND`, the address from `config.toml`, and a token of one space. Each exits non-zero, names the listener and `--token-file`, logs no "listening on" and does not create the data dir | pass |
| By hand: `lsof` on a server started with loopback binds shows `127.0.0.1:1401` and `127.0.0.1:8401` only | pass |

### 2. The token rule

| Check | Result |
| --- | --- |
| New, "every_route_but_health_and_sign_in_needs_the_token": every route of the OpenAPI document (31 routes on 22 paths, the raw, html and part routes and `/api/events` among them), `POST`, `GET` and `DELETE /mcp`, and unknown paths under `/api` and `/mcp`. With no credentials, a wrong bearer, the bare token without `Bearer` and a wrong cookie each answers 401 `unauthorized` with `WWW-Authenticate: Bearer`. Only `/healthz` and `POST /api/session` are open. Every `GET` passes with the bearer header and with the session cookie | pass |
| Mutation check: with paths under `/mcp/` taken out of the guard the test fails at `GET /mcp/` | pass |
| New, "the_stdio_bridge_reaches_mcp_only_with_the_token": `mailroom mcp` against a server with a token file. Without a token and with a wrong one, both requests come back as JSON-RPC errors that say "needs its access token". With the token file, `initialize` and `list_inboxes` answer | pass |
| By hand on a token server: `//api/inboxes`, `/%61pi/inboxes`, `/API/inboxes`, `/api;x/inboxes`, `/api%2finboxes` and `/healthz/../api/inboxes` reach the web app's file handler, never a route. `/api//inboxes`, `/api/./inboxes`, `/api/session/../inboxes` and `/mcp/x` answer 401. `?token=` and Basic auth are not accepted | pass |

The guard is one middleware around the whole router, `/mcp` included, so rmcp's own host check being off (milestone 06) leaves nothing uncovered. The bridge sends the bearer header on every POST.

Two things the rule leaves out on purpose, both as decided in 0005:

- The web app's files load without the token, so the token prompt can show. They hold no mail. The test asserts it.
- SMTP is not behind the HTTP token. See open decision 4.

### 3. Host and Origin

| Check | Result |
| --- | --- |
| New, "every_route_refuses_a_foreign_host_and_a_foreign_origin": the same route list plus `/`, a client route and an asset. A rebinding host, `127.0.0.1.evil.test`, no Host at all, a foreign Origin, another port on localhost and Origin `null` (the sandboxed mail frame) each answer 403 `forbidden_host`. On a token server a valid session cookie with a foreign Origin answers 403 on every route | pass |
| Existing unit test, extended: `[::1].evil.test`, `[::1]evil.test:8025` and `[::1` are refused | pass after `bc72c82` |
| By hand: HTTP/1.0 without Host 403. Two Host headers: the first is the one checked. `0x7f.1` and `127.1` are refused, since only what parses as an IP literal counts as one | pass |

The checks look at headers a browser sets. A request that carries no Origin, which is every cross-site `GET` from a link, a frame or an image tag, passes them. See open decision 1.

### 4. The HTML sandbox

| Check | Result |
| --- | --- |
| New, "served_mail_never_gets_a_policy_that_runs_scripts_or_loads_remote_content": a message with a scripted HTML body and HTML, SVG and XHTML attachments. `/html`, `/raw` and every part, inline and as a download, carry `nosniff` and a policy with `sandbox` (never `allow-scripts` or `allow-same-origin`), `default-src 'none'`, `img-src data:` and no source list for scripts, frames, objects, fonts or connections. `remote=1` adds `https: http:` to `img-src` and nothing else, with `Referrer-Policy: no-referrer` | pass |
| Existing e2e "no script in an HTML message runs": a script element, an `onerror` handler and a `javascript:` link | pass |
| New e2e "a hostile message loads nothing from the network until remote images are asked for": the body and an HTML attachment try a meta refresh, a stylesheet, `@import`, a font, autoplay video and audio, a frame, `object`, `embed`, a script file, `fetch`, an auto-submitting form, images in five forms and a prefetch. Chromium sends no request while the reader, each of its tabs, the body in a tab of its own and the attachment in a tab of its own are open. After "Load remote images" the frame loads `/pixel.gif`, `/srcset.gif`, `/poster.gif`, `/background.gif`, `/svg-image.gif` and `/prefetch`, and none of the others | pass |

Two notes:

- With remote images on, Chromium also follows `<link rel="prefetch">`. The policy lets a resource hint through once any source list allows its URL. It is one more `GET` to a URL the sender chose, which an image already is.
- The app itself has no `v-html` and no `innerHTML`. Extracted links are `http` and `https` only (`crates/mail/src/extract.rs`), so the link buttons cannot carry a `javascript:` URL.

### 5. Secrets

| Check | Result |
| --- | --- |
| Existing, `apps/server/tests/release.rs` "the_relay_password_never_reaches_logs_the_api_or_sqlite" | pass |
| New, same file, "the_token_and_the_smtp_logins_never_reach_logs_the_api_mcp_or_sqlite": a server with a token file and an auth file holding a bcrypt entry and a `{PLAIN}` entry. A wrong SMTP login, a right one per entry, then 28 API answers with their headers (each of seven paths with no token, a wrong token, the bearer and the cookie, `/api/info` and `/api/openapi.json` among them), five MCP tool results and the sign-out. Then every file of the data dir after close, and every log line at TRACE. None holds the token, the bcrypt hash, either password, the wrong guess, or the base64 forms AUTH sends | pass |
| By hand: the binary with `MAILROOM_LOG=trace`, bearer, cookie and wrong-token requests, MCP through the bridge and an SMTP login. `grep -c` for the token and the SMTP password in the log, the data dir and four API answers gave 0 | pass |

The one answer that carries the token is the `Set-Cookie` of a successful `POST /api/session`, which goes back to whoever just sent the token. That is the session cookie decision 0005 describes.

Startup errors name files and line numbers, never content: the auth file error has its own test, the token and password file errors print the path. One edge: a `config.toml` that is not valid TOML is reported with the offending line, so a secret someone wrote there on a broken line would show on stderr. Secrets do not belong in that file and a valid file with one is refused by key name.

Mail text is not on the briefing's list of secrets, but it does reach the log at DEBUG. See open decision 6.

### 6. No outbound request without a user action

| Check | Result |
| --- | --- |
| Existing, `apps/server/tests/checks.rs` "no_request_leaves_until_the_link_check_runs": ingest and every read of the reader and the Checks tab | pass |
| New, same file, "no_mcp_tool_sends_a_request_and_a_release_only_reaches_the_relay": `list_inboxes`, `search_messages`, `get_message` with every body, `wait_for_message`, `get_links`, `get_code` and `delete_messages` open no connection to the counting server the mail's links point at, nor to the relay. `release_message` opens one connection, to the relay | pass |
| The new e2e journey in item 4: the browser side | pass |
| Read of the code: the server has two places that open an outbound connection, `crates/mail/src/check/links.rs` (reqwest, only from `POST .../link-check`) and `apps/server/src/relay.rs` (lettre, only from a release). The web app loads nothing from another host. Its caniemail.com links open on a click | pass |

### 7. Focused read

Findings, each with its fix and test:

- **HTTP on the SMTP port (medium).** `curl -X POST --data-binary @commands http://127.0.0.1:1401/` stored a mail in `default`: the request line and headers each got 500, then the body's `EHLO`, `MAIL`, `RCPT` and `DATA` ran. A browser can send that POST from any page, since port 1025 is not on its blocked list. The page could not read anything back, but it could plant mail, and `get_message` then handed the planted code to an agent. Now a line that starts with an HTTP method answers 554 and closes the connection. Test: `crates/smtp` "an_http_request_ends_the_session_before_its_body_runs". By hand after the fix: the same curl stores nothing and Python `smtplib` still delivers.
- **Wrong SMTP logins (low).** With an auth file, one session could try passwords without end. The tenth wrong login now answers `421 4.7.0` and closes. Test: "too_many_wrong_logins_close_the_connection". By hand: nine 535, then 421, then the connection is closed. This bounds one connection. It is not rate limiting: a client can reconnect.
- **Line length (low).** The limit was checked only when a line was still incomplete, so a line that arrived whole passed up to about 8 KB (measured: 8,000 bytes passed, 12,000 did not). Memory was bounded either way. Now 4,096 bytes is the limit in both cases. Test: "a_command_line_over_the_limit_ends_the_session".
- **Silent relay (low).** lettre's async transport applies its timeout to the connect only. A relay that took the connection and never sent its greeting held `POST .../release` and `release_message` open for more than six minutes in a test, until it was stopped. The whole conversation now has 30 s and the attempt is recorded as failed. Test: `relay::tests::a_relay_that_stays_silent_is_given_up_on`.
- **Bracketed Host (low).** See item 3.

Checked without a finding:

- **Limits.** JSON bodies 1 MiB, raw ingest at the message size limit, `/mcp` bodies 4 MiB (rmcp's default), `q` 1,000 characters, id lists, 32 SSE topics, 50 release recipients, 200 links per check. SMTP: message size while reading, recipients, 256 sessions, a 300 s idle timeout. 400,000 pipelined `NOOP` in one write were answered in under a second on a debug build.
- **Paths.** `--web-dir` serves plain path components only, and `/../Cargo.toml` is 404 (existing test). A part id is looked up in the parsed message, never on disk. Export writes `<id>.eml` from ids that parse as ULIDs. Download file names are reduced to safe ASCII plus the RFC 5987 form.
- **SQL.** Search text reaches SQLite as bound values. The FTS expression quotes user text as FTS strings.
- **Error messages.** REST logs a store error and answers "Storage failed". MCP puts the store error's text in the tool result. The texts are sqlx and I/O messages. I found no path or secret in them.
- **Dependencies.** `cargo deny check advisories` (0.22.2, default config, RustSec database of 2026-11-29): no advisory for a crate in `Cargo.lock`. The repo has no `deny.toml` and CI does not run this.

## Open decisions

Each of these changes who can reach Mailroom, what the token means, what is kept private or what is logged, so none is decided here.

1. **Cross-site requests without an Origin.** A page on another site can frame or link `http://127.0.0.1:8025/api/messages/latest/html?remote=1`. The browser sends no Origin on such a `GET`, the checks pass, and on a server without a token the newest mail's remote images load with nobody clicking in Mailroom. The page cannot read the mail. It can also frame the UI itself and try to get clicks on Delete or Release. Recommendation: refuse requests to `/api` and `/mcp` that carry `Sec-Fetch-Site: cross-site`. Browsers send that header, scripts and agents do not, so they are unaffected, and the app's own frame is `same-origin`. Leave framing of the UI alone unless nobody opens Mailroom in an IDE preview pane, because `frame-ancestors` would blank it there.

   **Decision:** Decided by Mike on 2026-11-29: refuse `Sec-Fetch-Site: cross-site` on `/api/*` and `/mcp`, leave UI framing alone. Also adds `--allow-host` for reverse proxies, which needs a token. Done in `552bc72`.
2. **Token strength.** Any non-empty token is accepted and wrong tokens are not slowed down, so a short token on a network bind can be guessed. Recommendation: refuse a token under 16 characters at startup and have the guide show `openssl rand -hex 24`. No throttle.

   **Decision:** Decided by Mike on 2026-11-29: refuse a token under 16 characters at startup, no throttle. Done in `552bc72`.
3. **Plain HTTP on a network bind.** The token, the session cookie and the mail cross the network unencrypted. Mailroom serves no TLS and `--url` takes `http://` only. Recommendation: say so in the guide and point to a TLS proxy. No built-in TLS for the first release.

   **Decision:** Decided by Mike on 2026-11-29: a guide note and an nginx example, no built-in TLS. Done in `0749466`.
4. **SMTP on a network bind.** The token does not cover SMTP, so with `--smtp-bind 0.0.0.0:1025` anyone on the network can send mail into Mailroom unless an auth file is set. They cannot read any. Recommendation: keep it, log one warning line at startup for a non-loopback SMTP bind without an auth file, and say it in the guide.

   **Decision:** Decided by Mike on 2026-11-29: one startup warning and a guide note, no behaviour change. Done in `b5353cc` and `0749466`.
5. **Data dir permissions.** The data dir is created with the process umask, here `drwxr-xr-x` with `mailroom.db` as `rw-r--r--`. On a shared Linux machine with open home directories other users can read captured mail. Only the TLS key is written for the owner. Recommendation: create the data dir as 0700 on Unix when Mailroom makes it, and leave an existing one as it is.

   **Decision:** Decided by Mike on 2026-11-29: 0700 when Mailroom creates the dir, an existing one is left alone. Done in `e0168b4`.
6. **Mail text in debug logs.** At DEBUG, rmcp logs every tool call and its result, which holds mail text, codes and links. At the default level it logs three INFO lines per MCP request. Recommendation: make the default filter `info,rmcp=warn`, and say in the guide that DEBUG and TRACE logs contain mail.

   **Decision:** Decided by Mike on 2026-11-29: default filter `info,rmcp=warn` and a guide note. Done in `b5353cc` and `0749466`.

Accepted as designed, listed so nobody rediscovers them: the session cookie holds the token itself for 30 days and signing out does not end other sessions. The link check requests whatever the mail links to, loopback and private addresses included. `remote=1` is a plain query parameter. A client that pipelines without reading its replies stalls its own session until the idle timeout.

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass, also `-p mailroom-server --features dev-clock` |
| `cargo test --workspace` | 191 passed, 0 failed. New: 3 in `crates/smtp`, 1 in `relay.rs`, 5 in `tests/security.rs`, 1 in `tests/release.rs`, 1 in `tests/checks.rs` |
| `cargo test -p mailroom-server --features dev-clock` | 85 passed |
| `export-types -- --check` | pass, 69 files. No wire type changed |
| `bun run typecheck`, `lint`, `test` | pass, 28 tests in 12 files |
| `bun run build && bun run e2e` with `MAILROOM_E2E_PORT_OFFSET=400` | 54 passed, 1 new |

No assertion of an existing test was changed or removed. The Host unit test got four more refused hosts, and the test helpers in `release.rs` and `checks.rs` take extra flags and a relay.

## Changes to shared files

- `crates/smtp/src/{lib.rs,connection.rs}`: the HTTP cut-off, `MAX_FAILED_LOGINS` and the line check.
- `apps/server/src/relay.rs`: `Relay` carries its timeout. `apps/server/src/http/access.rs`: `host_name`.
- `docs/contracts/mail-model.md`: the three ways a session ends early, and the 30 s of a release.
- `apps/server/tests/live/mod.rs`: `Live::start_with_token`.
- No migration, no wire type, no locale key, no change under `apps/web/src`.

## Not verified

- WebKit and Firefox for the new journey. It ran in Chromium. Its assertions avoid engine-specific sets, so the WebKit run of the reader journeys can include it.
- A real DNS rebinding and a real cross-site page in a browser. The Host, Origin and SMTP checks were made with the headers and bytes a browser would send. Whether Chrome's local network prompt would have stopped the POST to the SMTP port before the fix was not tried.
- Linux and Windows. The data dir modes in open decision 5 were read on macOS, and the Linux case is inferred from the umask.
- TLS to a relay, and a relay that stalls in the middle of a conversation instead of at its start. The timeout wraps the whole send, so both end the same way.
- Performance. No benchmark was run, as agreed. The three SMTP changes add one comparison per command line and one match arm.

## Other notes

- The commits say `Co-Authored-By: Claude Fable 5.2`, the model that wrote them, as in milestone 07.
- The scratch directory is shared between the agents of this session. Early in the pass I removed `scratchpad/d1`, and `scratchpad/d2` if it was there, taking them for my own. They were data dirs of the guide agent's demo servers, which were stopped by then. Nothing in the repo was touched.

## Follow-ups

- Add `cargo deny check advisories` to CI with a `deny.toml`.
- `Authorization: bearer <token>` in lowercase is refused. RFC 9110 makes the scheme case-insensitive.
- A request with two Host headers is answered from the first. RFC 9112 asks for 400.
