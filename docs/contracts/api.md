# API contract

This contract owns the client-facing surface: REST resources, the search language, wait and assert, live events and MCP tools. The [mail model](mail-model.md) owns what the data means. The generated OpenAPI document, once milestone 03 adds it, is the exact schema. This file owns the names, types, rules and limits it has to follow. Settled in milestone 01 on 2026-11-29.

## Conventions

- Everything lives under `/api`, except `/healthz` and `/mcp`. JSON keys are `snake_case`.
- Times are RFC 3339 in UTC with millisecond precision, such as `2026-11-29T14:30:00.123Z`. Ids are ULIDs, written in uppercase and accepted in any case.
- An inbox name in a path or parameter is normalized like an SMTP username ([mail model](mail-model.md#inbox-routing)), so `Shop` and `shop` name the same inbox. A name that normalizes to nothing is `invalid_request`.
- Lists are cursor-paginated, newest first: `?limit=` (default 50, max 500) and `?before=<id>`. The response is `{ items, next_cursor, total }`. `next_cursor` is the id to pass as `before` for the next page, or `null` on the last page. `total` counts every item that matches, across pages.
- Endpoints that take a search query call the parameter `q` and also take `tz`, an IANA zone (`Europe/Vienna`) or a fixed offset (`+01:00`), default `UTC`. It only affects dates and times in `q` ([dates and times](#dates-and-times)).
- Mutations that select many messages take either `ids` or `q`, never both.
- Reading a message never changes its read flag. The UI marks messages read with `PATCH /api/messages`.
- With a token configured, every request except `/healthz` and `POST /api/session` needs `Authorization: Bearer <token>` or the session cookie ([0005](../decisions/0005-network-exposure.md)).

### Errors

Errors are `{ error: { code, message, details? } }`. `code` is stable and listed in the OpenAPI document. `message` is an English sentence for people and agents.

| Code | Status | When | `details` |
| --- | --- | --- | --- |
| `invalid_request` | 400 | A parameter or body field is missing, malformed or over a limit | `{ field }` |
| `invalid_query` | 400 | `q` does not parse | `{ position, length, expected }`, see [search errors](#errors-in-queries) |
| `unauthorized` | 401 | A token is configured and the request has none or a wrong one | |
| `forbidden_host` | 403 | `Host` or `Origin` fails the DNS rebinding check | |
| `not_found` | 404 | Unknown inbox, message, part or route | `{ resource }` |
| `method_not_allowed` | 405 | Known path, wrong method | |
| `wait_timeout` | 408 | A wait ran out of time | `{ matched, timeout_ms }` |
| `relay_not_configured` | 409 | A release with no relay in `config.toml` | |
| `payload_too_large` | 413 | A body over its limit | `{ limit }` |
| `unsupported_media_type` | 415 | Ingest without `message/rfc822` | |
| `release_blocked` | 422 | A release recipient fails the allowlist | `{ recipients }` |
| `internal` | 500 | A bug or a storage failure | |
| `relay_failed` | 502 | The relay refused or could not be reached | `{ reply }` |
| `ingest_busy` | 503 | The ingest queue is full. Sends `Retry-After: 1` | |
| `insufficient_storage` | 507 | Free disk is below the reserve | |

### Limits

| What | Limit |
| --- | --- |
| JSON request body | 1 MiB |
| Raw ingest body | the message size limit (default 25 MB, `--max-message-size`) |
| `q` | 1,000 characters, 50 terms, 8 levels of parentheses |
| `ids` | 1,000 in a `PATCH` body, 100 in a `DELETE` query string |
| `add_tags`, `remove_tags` | 32 each, names per the [mail model](mail-model.md#tags) |
| Tag rules per inbox | 50 |
| Wait | `timeout` up to 120 s, `count` up to 100 |
| Assert | `within` up to 120 s |
| SSE | 32 topics per stream, a comment line every 15 s as keepalive |
| Link check | 200 links, 8 at a time, 5 s per link, 5 redirects, 30 s in total |
| Release | 50 recipients |

## Resources

| Method and path | Request | Response | Purpose |
| --- | --- | --- | --- |
| `GET /api/info` | | `Info` | Version, ports, data dir, counts, the relay without secrets |
| `POST /api/session` | `{ token }` | 204, sets the cookie | The UI token prompt. 401 on a wrong token |
| `DELETE /api/session` | | 204, clears the cookie | Sign out of the UI |
| `GET /api/inboxes` | | `{ items: InboxSummary[] }` | All inboxes, sorted by name, not paginated |
| `GET /api/inboxes/{inbox}` | | `Inbox` | One inbox with its settings. 404 if unknown |
| `PATCH /api/inboxes/{inbox}` | `InboxPatch` | `Inbox` | Change settings. An unknown name is created first, as a first mail would |
| `DELETE /api/inboxes/{inbox}` | | 204 | Delete the inbox, its settings and its mail |
| `GET /api/inboxes/{inbox}/rules` | | `RuleList` | The inbox's tag rules in the order they run |
| `PUT /api/inboxes/{inbox}/rules` | `RuleList` | `RuleList` | Replace the rules as a whole. The answer has the tags normalized |
| `GET /api/inboxes/{inbox}/messages` | `q`, `tz`, `limit`, `before` | `Page<MessageSummary>` | Same as `/api/messages` with `inbox:<inbox>` added to `q`. An unknown inbox is an empty page |
| `GET /api/messages` | `q`, `tz`, `limit`, `before` | `Page<MessageSummary>` | Search across inboxes |
| `POST /api/messages` | raw body, `?inbox=`, `?from=`, `?to=` (repeatable) | 201 `MessageSummary` | Ingest one message without SMTP |
| `PATCH /api/messages` | `MessagesPatch` | `{ updated }` | Read flag and tags, by `ids` or `q` |
| `DELETE /api/messages` | `?ids=a,b` or `?q=` with optional `?inbox=`, `?tz=` | `{ deleted }` | Delete by ids or query. `q=` (empty) with `inbox=` clears that inbox |
| `GET /api/messages/{id}` | | `MessageDetail` | One message |
| `DELETE /api/messages/{id}` | | 204 | Delete one message |
| `GET /api/messages/{id}/raw` | `?download=1` | `message/rfc822` | The stored bytes, unchanged |
| `GET /api/messages/{id}/html` | `?remote=1` | `text/html` | The HTML body for the sandboxed viewer. 404 without an HTML part |
| `GET /api/messages/{id}/parts/{part}` | `?download=1` | the part's type | One decoded part |
| `GET /api/messages/{id}/links` | `?kind=` | `{ items: Link[] }` | Extracted links in document order |
| `GET /api/messages/{id}/codes` | | `{ items: Code[] }` | Extracted codes, primary first |
| `GET /api/messages/{id}/html-check` | | `HtmlCheck` | HTML check against caniemail, cached per message. 404 without an HTML part |
| `GET /api/messages/{id}/link-check` | | `LinkCheckList` | The last link check. Sends no request: empty with `checked_at` null until it runs |
| `POST /api/messages/{id}/link-check` | `?include_one_time=` (default false) | `LinkCheckList` | Run the link check now and store it. Verify, reset and magic links are skipped unless `include_one_time=true`, because some frameworks answer HEAD with their GET handler and use the link up |
| `POST /api/messages/{id}/release` | `ReleaseRequest` | `Release` | Send the message to the relay |
| `GET /api/tags` | `?inbox=` | `{ items: { name, count }[] }` | Tags with message counts, sorted by name |
| `GET /api/wait` | see [wait](#wait) | `WaitResult` | Long poll for matching mail |
| `POST /api/assert` | `AssertRequest` | `AssertResult` | One test assertion |
| `GET /api/events` | `?topics=` | `text/event-stream` | See [live events](#live-events) |
| `GET /api/openapi.json` | | OpenAPI 3.1 | The generated document |
| `GET /healthz` | | `{ status, version }` | 200 `ok`, or 503 `unavailable` when SQLite fails a read. No token needed |

Rules:

- `{id}` accepts `latest`, the newest message, with an optional `?inbox=`. It works on every `/api/messages/{id}` path. With no message it is 404.
- `{part}` is the part's dotted MIME path as in IMAP: `1`, `2`, `2.1`. A single-part message has part `1`.
- `/html` inlines `cid:` images as `data:` URLs, adds `target="_blank" rel="noopener noreferrer"` to links, and sends `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src data:` plus `https: http:` with `?remote=1`. Scripts never run.
- `POST /api/messages` routes like SMTP: an `X-Inbox` header wins, then `?inbox=`, then `default`. The envelope sender is `?from=` or the `From` address. The envelope recipients are `?to=` or every `To`, `Cc` and `Bcc` address.
- `PATCH /api/messages` and `DELETE /api/messages` need exactly one of `ids` and `q`. Neither or both is `invalid_request`. `q` may be empty, which selects every message, or every message in `inbox`.
- `PATCH /api/inboxes/{inbox}` replaces each top-level key it contains and keeps the rest. Tag rules are not part of it: they have their own route, `PUT /api/inboxes/{inbox}/rules`, so the rules editor saves them on their own (Mike, 2026-11-29). A rule with a bad query fails there with `invalid_query` and `details.rule`, its index.
- In that patch, `max_messages` and `max_age_hours` are null or at least 1, and `chaos` is replaced as a whole, so a trigger it leaves out is off. A value out of range is `invalid_request` with `details.field`, such as `chaos.rcpt_to.code`. A lower cap deletes the mail over it before the response, and the response carries the counts after that.

### Shapes

Field names and types. `?` marks a field that can be `null`. The OpenAPI document is exact.

| Type | Fields |
| --- | --- |
| `Address` | `name?: string`, `address: string` |
| `InboxSummary` | `name`, `total: int`, `unread: int`, `latest_at?: time`, `chaos: bool` (any trigger on), `created_at: time` |
| `Inbox` | `InboxSummary` plus `settings: InboxSettings` |
| `InboxSettings` | `max_messages?: int` (null is off), `max_age_hours?: int` (null is off), `plus_address_tags: bool`, `chaos: { mail_from?, rcpt_to?, auth? }` each `{ code: int 400..599, probability: int 0..100 }` |
| `RuleList` | `items: { q, tags: string[] }[]`, in the order the rules run. `q` empty matches every message, `tags` holds at least one |
| `InboxPatch` | any subset of the `InboxSettings` keys |
| `MessageSummary` | `id`, `inbox`, `received_at: time`, `date?: time`, `message_id?: string`, `from?: Address`, `to`, `cc`, `bcc`, `reply_to: Address[]`, `subject: string` (empty if none), `snippet: string`, `size: int` (raw bytes), `attachment_count`, `link_count`, `code_count: int`, `has_html: bool`, `read: bool`, `tags: string[]` |
| `MessageDetail` | `MessageSummary` plus `text?: string`, `html?: string` (as sent), `headers: { name, value }[]` (in order, RFC 2047 decoded), `parts: Part[]` (one root), `attachments: Attachment[]` (tree order), `envelope: { mail_from: string, rcpt_to: string[] }`, `smtp_username?`, `client_addr?: string` (null without SMTP), `helo?: string`, `links: Link[]`, `codes: Code[]`, `releases: Release[]`, `parse_error?: string` |
| `Part` | `part: string`, `content_type`, `charset?`, `disposition?: inline \| attachment`, `filename?`, `content_id?`, `size: int`, `sha256?: string` (leaf parts), `children: Part[]` |
| `Attachment` | `part`, `filename?`, `content_type`, `content_id?`, `inline: bool`, `size: int`, `sha256: string` |
| `Link` | `url`, `text: string`, `source: html \| text \| header` (`header` for a `List-Unsubscribe` URL found in no body), `kind: verify \| reset \| magic \| unsubscribe \| other`, `primary: bool` |
| `Code` | `value`, `confidence: high \| low`, `primary: bool` |
| `MessagesPatch` | `ids?: id[]` or `q?: string` with `inbox?`, `tz?`, then `read?: bool`, `add_tags?: string[]`, `remove_tags?: string[]` |
| `LinkCheck` | `url`, `ok: bool` (final answer 2xx), `status?: int` (final answer), `final_url?: string` (after redirects), `redirects: { status: int, url }[]`, `error?: timeout \| dns \| connect \| tls \| too_many_redirects \| invalid_url \| protocol`, `skipped: bool` (a one-time link that got no request: `ok` false, no status, no error), `ms: int` |
| `LinkCheckList` | `items: LinkCheck[]` (one per distinct http and https link, in document order), `checked_at?: time` |
| `HtmlCheck` | `dataset_revision`, `score: int 0..100`, `pass: bool` (score at least 75), `features: int` (caniemail features found), `issues: { feature, title, severity: error \| warning, clients: string[], line?: int }[]`, `clients: { client, score: int, unsupported: string[], partial: string[] }[]`. An issue's `clients` lack the feature (`error`) or support it in part (`warning`), so one feature can give two issues. `score` is the share of supported feature and client pairs over every client caniemail tested, partial support counting half |
| `ReleaseRequest` | `to?: string[]` (default: the envelope recipients), `from?: string`, `subject_prefix?: string` |
| `Release` | `id`, `at: time`, `to: string[]`, `from?: string`, `subject_prefix?: string`, `ok: bool`, `reply: string` (the relay's last SMTP reply) |
| `Info` | `version`, `git_sha`, `smtp: { addr, auth: bool, tls: none \| starttls \| implicit }`, `http: { addr }`, `data_dir`, `inbox_count`, `message_count`, `db_bytes: int`, `relay?: { host, port, tls, username? }`, `token_required: bool` |

## Search language

Gmail-like. Free words and phrases match the message text. Fields, flags and ranges narrow it down. One parser in `crates/mail` serves search, tag rules, wait, assert and MCP.

### Grammar

```ebnf
query    = ws* [ and_expr ] ws* ;
and_expr = or_expr { ws+ [ "AND" ws+ ] or_expr } ;
or_expr  = unary { ws+ "OR" ws+ unary } ;
unary    = [ "-" ] atom ;
atom     = "(" ws* and_expr ws* ")" | field | phrase | word ;
field    = name ":" value ;
name     = "from" | "to" | "cc" | "bcc" | "subject" | "inbox" | "tag"
         | "message-id" | "header" | "is" | "has"
         | "after" | "before" | "larger" | "smaller" ;
value    = phrase | word ;
phrase   = '"' { char - ( '"' | "\" ) | "\" ( '"' | "\" ) } '"' ;
word     = wchar { wchar } [ "*" ] ;
wchar    = any char except whitespace, "(", ")", '"' ;
ws       = whitespace ;
```

- **Precedence**: `-` binds tightest, then `OR`, then AND. `a b OR c` means `a AND (b OR c)`, as in Gmail. Parentheses group.
- **Operators**: `OR` and `AND` are operators only in uppercase. `or` is a word. `AND` is the same as a space.
- **Negation**: a `-` at the start of a term negates it: `-tag:x`, `-"phrase"`, `-(a OR b)`. A `-` inside a word is part of the word (`e-mail`).
- **Words**: a word that starts with a known field name and a colon is a field term. Any other `name:` is `invalid_query`, so typos like `form:` fail loudly. Quote text with a colon: `"https://shop.test"`.
- **Escaping**: only inside quotes, `\"` and `\\`. Outside quotes, quote the word instead.
- **Prefix**: a `*` at the end of a word matches token prefixes, on free words and the text fields (`from`, `to`, `cc`, `bcc`, `subject`). Anywhere else it is `invalid_query`.
- **Case**: field names, flag values, units and keywords are case-insensitive. Text matching folds case and diacritics. `inbox` and `tag` values are lowercased.
- **Empty**: an empty query matches every message. A query of only negated terms matches every message without them.

### Terms and how they run

The store has one FTS5 table (tokenizer `unicode61 remove_diacritics 2`) with the logical columns `subject`, `from`, `to`, `cc`, `bcc`, `text`, `html_text` and `headers`, and the summary table for everything else. Milestone 02 may lay the columns out differently as long as every row of the [test table](#test-table) holds.

| Term | Matches | Runs as |
| --- | --- | --- |
| `word`, `word*` | the word's tokens, in order, in any column but `headers` | FTS phrase `"tok1 tok2"`, prefix `"tok"*`, on `{subject from to cc bcc text html_text}` |
| `"a phrase"` | the tokens adjacent and in order | FTS phrase |
| `from:` | name or address of the sender | FTS phrase on `from` |
| `to:` | any recipient: To, Cc, Bcc header or envelope-only | FTS phrase on `{to cc bcc}` |
| `cc:`, `bcc:` | Cc header; Bcc header plus envelope recipients not in the headers | FTS phrase on `cc` or `bcc` |
| `subject:` | the decoded subject | FTS phrase on `subject` |
| `inbox:name` | the normalized inbox name | SQL `inbox = ?` |
| `tag:name` | the tag, exact | SQL `EXISTS` on tags |
| `message-id:id` | the `Message-ID`, angle brackets optional | SQL `message_id = ?` |
| `header:Name` | a header with that name exists | FTS phrase of the name tokens on `headers` |
| `header:Name=value` | that header, with a value starting with the value's tokens | FTS phrase `"name tokens value tokens"` on `headers` |
| `is:read`, `is:unread` | the read flag | SQL `read` |
| `has:attachment`, `has:link`, `has:code`, `has:html` | a count above 0, or an HTML part | SQL on the summary |
| `after:x`, `before:x` | received at or after x, received before x | SQL on `received_at` |
| `larger:n`, `smaller:n` | raw size above n, below n | SQL on `size` |

- Every user word reaches FTS5 as a quoted string with `"` doubled, so FTS5 syntax in a query is always literal.
- A value that tokenizes into several tokens becomes a phrase: `from:alice@shop.test` is the phrase `alice shop test`.
- Each term compiles to a SQL condition (`rowid IN (SELECT rowid FROM fts WHERE fts MATCH ?)` for FTS terms) and the boolean tree to `AND`, `OR` and `NOT`. Merging positive FTS terms of one AND group into a single `MATCH` is an allowed optimization.
- `header` lines are indexed as `Name: value`, decoded, except the trace headers `Received`, `X-Received`, `DKIM-Signature`, `X-Google-DKIM-Signature`, `Authentication-Results` and `ARC-*`, so `header:Received` matches nothing (Mike, 2026-11-29). `header:` with a quoted value takes spaces: `header:"List-Id=Shop news"`.

### Dates and times

`after:` and `before:` take one of these. `after:` is inclusive, `before:` exclusive, so `after:2026-11-28 before:2026-11-29` is the whole 28th.

| Form | Example | Means |
| --- | --- | --- |
| Date | `2026-11-28` | Midnight at the start of that day in `tz` |
| Date and time | `2026-11-28T14:30`, `2026-11-28T14:30:15` | That moment in `tz` |
| With offset | `2026-11-28T14:30Z`, `2026-11-28T14:30+01:00` | That moment, `tz` ignored |
| Time | `14:30`, `14:30:15` | Today in `tz` at that time |
| Duration | `30s`, `10m`, `2h`, `3d`, `1w` | Now minus the duration |
| Keyword | `today`, `yesterday` | Midnight at the start of that day in `tz` |

- `tz` comes from the request. The UI sends the browser's IANA zone. Without one, `UTC`.
- A local time that falls in a DST gap moves forward to the first valid moment. One that occurs twice takes the earlier.
- Durations are whole numbers with one unit: `s`, `m` (minutes), `h`, `d`, `w`.

Sizes for `larger:` and `smaller:` are a whole number with an optional unit, case-insensitive: none or `b` for bytes, `k` or `kb` for 1,024, `m` or `mb` for 1,048,576. `larger:` is strictly above, `smaller:` strictly below.

### Errors in queries

An invalid query is `invalid_query`, never an empty result. `details.position` is the 0-based offset of the error in Unicode code points, `details.length` the length of the bad token (0 at the end of input), and `details.expected` a short phrase such as `a value` or `a date like 2026-11-28`. `message` says what is wrong and how to fix it.

### Test table

`now` is `2026-11-29T12:00:00Z`. `tz` is `UTC` unless the row says otherwise. These rows become the parser and store tests in milestone 02.

| # | Query | Meaning |
| --- | --- | --- |
| 1 | `reset` | Token `reset` in the subject, an address, the text or the HTML text |
| 2 | `Reset PASSWORD` | Tokens `reset` and `password`, anywhere, in any order |
| 3 | `"reset your password"` | The three tokens adjacent and in order |
| 4 | `pass*` | A token starting with `pass` |
| 5 | `e-mail` | The phrase `e mail` |
| 6 | `a or b` | Tokens `a`, `or` and `b`. Lowercase `or` is a word |
| 7 | `from:alice@shop.test` | Phrase `alice shop test` in the sender |
| 8 | `from:shop.test` | Phrase `shop test` in the sender, so any address at that domain |
| 9 | `FROM:Alice` | Same as `from:alice` |
| 10 | `to:bob` | Token `bob` in To, Cc or an envelope-only recipient |
| 11 | `bcc:audit@shop.test` | Phrase `audit shop test` in the Bcc header or the envelope-only recipients |
| 12 | `subject:"order confirmed"` | Phrase `order confirmed` in the subject |
| 13 | `inbox:Shop` | `inbox = 'shop'` |
| 14 | `tag:checkout` | Has the tag `checkout` |
| 15 | `message-id:<abc@shop.test>` | `message_id = 'abc@shop.test'`. Same without brackets |
| 16 | `header:X-Mailer=Laravel` | Phrase `x mailer laravel` in the headers |
| 17 | `header:List-Unsubscribe` | Phrase `list unsubscribe` in the headers |
| 18 | `is:unread has:attachment` | Unread and at least one attachment |
| 19 | `has:code -has:link` | At least one code and no links |
| 20 | `after:10m` | `received_at >= 2026-11-29T11:50:00Z` |
| 21 | `before:2026-11-29`, `tz=Europe/Vienna` | `received_at < 2026-11-28T23:00:00Z` |
| 22 | `after:2026-11-28 before:2026-11-29` | `2026-11-28T00:00:00Z <= received_at < 2026-11-29T00:00:00Z` |
| 23 | `after:14:30`, `tz=Europe/Vienna` | `received_at >= 2026-11-29T13:30:00Z` |
| 24 | `after:2026-11-29T08:00Z`, `tz=Europe/Vienna` | `received_at >= 2026-11-29T08:00:00Z`. The offset wins |
| 25 | `after:yesterday` | `received_at >= 2026-11-28T00:00:00Z` |
| 26 | `larger:500k` | `size > 512000` |
| 27 | `smaller:2MB` | `size < 2097152` |
| 28 | `from:shop subject:reset OR subject:verify` | From `shop`, and subject `reset` or `verify` |
| 29 | `(from:a OR from:b) -tag:spam` | From `a` or `b`, without the tag `spam` |
| 30 | `-"newsletter"` | Every message without the token `newsletter` |
| 31 | `"say \"hi\" now"` | Phrase `say hi now` |
| 32 | (empty) | Every message |
| 33 | `subject:"unclosed` | `invalid_query`, position 8, length 9: unclosed quote |
| 34 | `form:alice` | `invalid_query`, position 0, length 4: unknown field `form` |
| 35 | `https://shop.test` | `invalid_query`, position 0, length 5: unknown field `https`. Quote it |
| 36 | `is:starred` | `invalid_query`, position 3, length 7: expected `read` or `unread` |
| 37 | `after:soon` | `invalid_query`, position 6, length 4: expected a date, time, duration or keyword |
| 38 | `larger:5x` | `invalid_query`, position 7, length 2: expected a size like `500k` |
| 39 | `tag:check*` | `invalid_query`, position 9, length 1: no prefix match on `tag` |
| 40 | `from:` | `invalid_query`, position 5, length 0: expected a value |
| 41 | `a OR` | `invalid_query`, position 4, length 0: expected a term after `OR` |
| 42 | `OR a` | `invalid_query`, position 0, length 2: expected a term before `OR` |
| 43 | `(a b` | `invalid_query`, position 0, length 1: unclosed parenthesis |
| 44 | `a)` | `invalid_query`, position 1, length 1: unexpected `)` |
| 45 | `-` | `invalid_query`, position 1, length 0: expected a term after `-` |

## Wait and assert

Both run through the live hub, never by polling. A wait subscribes to the hub first, then checks stored messages, then waits for new ones, so a message committed between the two steps is never missed.

### Wait

`GET /api/wait` holds the request until enough matching messages exist, then answers 200. When the timeout runs out it answers 408 `wait_timeout`. A client that disconnects cancels the wait.

| Parameter | Default | Meaning |
| --- | --- | --- |
| `inbox` | required | The inbox to watch. An unknown name waits for its first mail |
| `q` | empty | A search query |
| `tz` | `UTC` | For dates in `q` |
| `since` | `now` | Which messages count, see below |
| `count` | 1 | How many matching messages to wait for, 1 to 100 |
| `timeout` | `10s` | `500ms`, `10s`, `2m`, or a bare number of seconds. Over 120 s is `invalid_request` |
| `extract` | `none` | `code` or `link`: only messages with a primary code or primary link count |

`since` takes:

- `now`: messages received after the server got the request.
- A message id: messages after it.
- An RFC 3339 time: messages received at or after it.
- A duration such as `2m`: messages from that far back. This is the form to use when the mail may already have arrived, as in "send, then wait".
- `0`: every stored message.

`WaitResult` is `{ messages: MessageSummary[], code?: string, link?: string }`. `messages` holds exactly `count` messages, oldest first, the first ones to match. `code` and `link` are the primary code and primary link of the last message, or `null`. So `curl -s ".../api/wait?inbox=shop&extract=code" | jq -r .code` prints the code.

### Assert

`POST /api/assert` checks one expectation and always answers 200 with the verdict, so a test framework can show the reason.

`AssertRequest` is `{ inbox, q?, tz?, since?, within?, expect }`. `inbox`, `q`, `tz` and `since` work as in wait, with `since` defaulting to `0`. `within` is a duration, default `0s`.

`expect` is one of:

| Form | Passes when |
| --- | --- |
| `"none"` | No message matches |
| `{ "count": 2 }` | Exactly that many messages match |
| `"has_code"` | The newest matching message has a primary code |
| `{ "has_link_kind": "reset" }` | The newest matching message has a link of that kind |
| `{ "subject_contains": "Reset" }` | The newest matching message's subject contains the text, case-insensitive |
| `{ "body_contains": "expires in 30 minutes" }` | The newest matching message's text, or its HTML as text, contains the text, case-insensitive |

With `within` above 0:

- `none` and `count` watch the whole window. They fail as soon as too many messages match and are judged at the end of the window otherwise.
- The message forms wait until a message matches or the window ends, then judge the newest match once.

`AssertResult` is `{ pass: bool, reason: string, matched: int, message_id?: id }`. `matched` counts the messages that match `q`. `message_id` is the message the expectation was judged on. `reason` always names the expectation and what was found, for example:

- `expected no message matching "to:bob" in inbox "shop", found 1 (01JDX...)`
- `expected 2 messages matching "tag:welcome" in inbox "shop", found 3`
- `expected a link of kind reset in the newest message matching "to:bob" in inbox "shop", found links of kind verify, other`
- `expected a message matching "to:bob" in inbox "shop" within 5s, none arrived`

## Live events

SSE at `GET /api/events?topics=inboxes,inbox:shop` with the topic and cursor scheme from V1Per ([0007](../decisions/0007-live-events.md)).

- Topics are `inboxes`, `inbox:<name>` and `message:<id>`. A malformed topic is `invalid_request`.
- Each frame has `id`, `event` and `data` (JSON). The `id` is `<boot>:<seq>`: `boot` is random per server start, and `seq` is one counter across all topics.
- A reconnect with `Last-Event-ID` replays the missed events of each subscribed topic from its ring. A different `boot`, or a ring that no longer holds the next event, sends `resync` with the topic instead, and the client re-reads it.
- Events say what changed. Only `message.added` carries data to show. The client re-reads anything else.

| Event | Topic | `data` | Sent by |
| --- | --- | --- | --- |
| `inbox.created` | `inboxes` | `{ inbox }` | First mail to a name (SMTP, `POST /api/messages`, ingest), `PATCH /api/inboxes/{inbox}` on a new name |
| `inbox.updated` | `inboxes` | `{ inbox }` | `PATCH /api/inboxes/{inbox}` |
| `inbox.deleted` | `inboxes` | `{ inbox }` | `DELETE /api/inboxes/{inbox}` |
| `inbox.counts` | `inboxes` | `{ inbox, total, unread }` | Any change to an inbox's counts, at most every 250 ms per inbox |
| `message.added` | `inbox:<name>` | `MessageSummary` | SMTP and `POST /api/messages`, after commit |
| `message.updated` | `inbox:<name>`, `message:<id>` | `{ inbox, ids }` and `{ id }` | `PATCH /api/messages` |
| `message.deleted` | `inbox:<name>`, `message:<id>` | `{ inbox, ids }` and `{ id }` | `DELETE /api/messages`, `DELETE /api/messages/{id}`, retention |
| `inbox.changed` | `inbox:<name>` | `{ inbox }` | In place of `message.updated` or `message.deleted` when one change touches more than 500 messages: re-read the list |
| `message.released` | `message:<id>` | `{ id, release_id, ok }` | `POST /api/messages/{id}/release` |
| `message.link_checked` | `message:<id>` | `{ id }` | `POST /api/messages/{id}/link-check` |
| `resync` | any | `{ topic }` | Resume could not replay |

## MCP tools

The `/mcp` endpoint (streamable HTTP) and the `mailroom mcp` stdio bridge expose the same tools. Each one calls the same service as its REST endpoint, with the same defaults unless the table says otherwise ([0006](../decisions/0006-mcp.md)).

- Every result carries `structuredContent` matching the tool's output schema and the same JSON as one text block, for clients that ignore structured output.
- A failure the agent can act on (not found, invalid query, timeout, no relay) is a tool result with `isError: true` and a text that says what to do next. Protocol errors are only for malformed calls.
- `release_message` is listed only when a relay is configured.

### Tools

| Tool | Parameters | Returns |
| --- | --- | --- |
| `list_inboxes` | none | `{ inboxes: { name, total, unread, latest_at }[] }` |
| `search_messages` | `query`, `inbox?`, `limit?` (default 10, max 50) | `{ messages: AgentSummary[], total }` |
| `get_message` | `id` (or `latest`), `inbox?`, `include?` (array of `text`, `html`, `headers`, `raw`, default `["text"]`), `max_chars?` (default 16,000, max 100,000) | `AgentMessage` |
| `wait_for_message` | `inbox`, `query?`, `since?` (default `now`), `timeout_seconds?` (default 30, max 120), `extract?` (`code`, `link`) | `{ message: AgentSummary, code?, link? }` |
| `get_links` | `id` (or `latest`), `inbox?`, `kind?` | `{ links: { url, text, kind, primary }[] }`, at most 100 |
| `get_code` | `id` (or `latest`), `inbox?` | `{ code?, confidence?, codes: { value, confidence }[] }` |
| `delete_messages` | `inbox`, `query?` | `{ deleted }` |
| `release_message` | `id`, `to?` (array) | `{ ok, to, reply }` |

`AgentSummary` is `{ id, inbox, received_at, from, to, subject, snippet, tags, primary_code?, primary_link? }`, with `from` and `to` as `Name <address>` strings. `AgentMessage` adds `cc`, `reply_to`, `attachments: { part, filename, content_type, size }[]`, `links` (first 20), `codes`, the requested bodies, `text_source: plain | html` when `text` is included, and `truncated: string[]` naming each body that was cut.

`wait_for_message` defaults to 30 s instead of 10 s, because an agent usually triggers the mail through a slower browser or HTTP tool.

### Descriptions

These are the tool descriptions, verbatim. Parameter descriptions in the schema follow the same style.

- `list_inboxes`: "List the inboxes in this Mailroom with their message and unread counts. Each app picks its inbox with its SMTP username; mail sent without one lands in 'default'."
- `search_messages`: "Find captured emails. query uses Gmail-like syntax: free words, \"exact phrases\", from:, to:, subject:, tag:, has:code, has:link, has:attachment, is:unread, after:10m, before:2026-11-28, larger:500k, -term to exclude, OR between terms. Returns newest first, with the primary code and link of each message when it has one."
- `get_message`: "Read one email by id, or the newest one with id 'latest' and an optional inbox. Returns the plain text body by default; HTML-only mail is converted to text. Ask for 'html', 'headers' or 'raw' only when you need them, since they are long. Bodies over max_chars are cut and end with a truncation note."
- `wait_for_message`: "Wait until an email matching query arrives in inbox and return it, with its one-time code and main link (verify, reset or magic login) when present. By default only mail that arrives after this call counts. If you already triggered the email, pass since: '2m' to include mail from the last two minutes. Set extract to 'code' or 'link' to wait only for a message that has one. Fails after timeout_seconds."
- `get_links`: "List the links in an email in document order, each with its anchor text and a kind: verify, reset, magic, unsubscribe or other. The primary link is the one a user would click to finish the flow."
- `get_code`: "Get the one-time code (OTP, PIN, verification code) from an email. code is the best candidate; codes lists every candidate with its confidence. code is null when the email has none."
- `delete_messages`: "Delete emails in one inbox. With a query, only the matching ones; without, every email in the inbox. Deleting is permanent. Use it to start a test from an empty inbox."
- `release_message`: "Send a captured email on to a real mailbox through the configured SMTP relay. Only do this when the user asked for it: the mail leaves this machine. Recipients default to the original ones."

### Body caps

Agents get text sized for a context window, not the full message.

- `max_chars` applies to each included body separately, counted in Unicode code points. `headers` returns at most 100 headers, each value cut at 1,000 characters.
- `text` is the `text/plain` body. Without one, it is the HTML converted to text, and `text_source` is `html`.
- HTML to text: `script`, `style` and `head` are dropped. Links become `anchor text (url)`, or the bare URL when the text equals it. Images become `[image: alt]` and are dropped when the alt text is empty, which removes tracking pixels. Table cells are separated by ` | `, rows by line breaks. Whitespace runs collapse, at most one blank line in a row, and lines are not wrapped. URLs are never shortened, since the agent may need to open them.
- A cut body ends at a character boundary, after the last line break within its final 200 characters if there is one, followed by `\n[truncated: 48213 more characters. Call get_message with a higher max_chars or fetch /api/messages/<id>/raw]`, with the real count and id.
- `raw` is cut the same way. Attachments are never inlined; `attachments` lists them and REST serves them.
