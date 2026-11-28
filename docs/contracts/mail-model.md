# Mail model

This contract owns what happens to a message from the SMTP session to deletion: inbox routing, parsing, the stored summary, extraction, tags and retention. The [API contract](api.md) owns how clients see it. Rules marked "settle in 01" are decided by milestone 01 and written here.

## Ingest

1. The SMTP session collects envelope sender, recipients, the AUTH username, the client address and the HELO name.
2. DATA streams into a buffer capped by the size limit (default 25 MB, `--max-message-size`). Over the limit, the server answers 552 and keeps nothing.
3. The message is parsed once, its summary, search text, extraction results and tags are built, and the raw bytes are compressed.
4. The writer commits it. Only then does the server answer 250 with the message id. A message is either fully stored or not stored at all.
5. After the commit, the hub wakes SSE streams and waits for that inbox.

A disk below the reserve, or an ingest queue that is full, answers 452 so the sender retries. A message that fails to parse is stored with its raw bytes and a `parse_error` field. It is never dropped.

## Inbox routing

- An inbox name is lowercase `[a-z0-9][a-z0-9-_.]{0,62}`. Names are normalized on the way in: lowercased, with other characters replaced by `-`.
- Order: an `X-Inbox` header if present, then the SMTP AUTH username, then `default`.
- With an SMTP auth file, the username comes from the file entry. An entry may name a different inbox than its username.
- An unknown inbox name creates the inbox with the default settings. Deleting an inbox deletes its messages. The next message to that name creates it again.
- Sendmail mode and `ingest` take `--inbox`, defaulting to `default`.

## Stored message

The summary each list shows: id (ULID, sortable by arrival), inbox, received at, `Date` header, `Message-ID`, from, to, cc, bcc (envelope recipients not in the headers), reply-to, subject, snippet (first 200 characters of text), size, attachment count, read flag, tags, and link and code counts.

The detail adds the text and HTML bodies, the full header list, the parts tree with attachments (file name, content type, content id, size, sha256), the envelope, the SMTP username, the client address, the extraction results and `parse_error`. Parts are cut from the raw message on read. Nothing beyond the summary, the search text and the extraction results is stored twice.

## Extraction

Every message gets its links and one-time codes extracted at ingest, so tests and agents can ask for them without parsing HTML.

- **Links**: every `href` in the HTML and every URL in the text, de-duplicated and kept in document order. Each link carries its URL, its anchor text, and its source (html or text). It also gets a `kind`: `verify`, `reset`, `magic`, `unsubscribe` or `other`, guessed from the anchor text, the path and `List-Unsubscribe`. The rules for `kind` and the test corpus are settled in 01.
- **Codes**: numeric or alphanumeric tokens of 4 to 10 characters next to words like code, OTP, PIN, verification or "Ihr Code". Each code carries a confidence (high, low). The patterns, English and German at least, are settled in 01 against the fixture corpus.
- The best code and the first `verify`, `reset` or `magic` link are flagged as `primary`. That is what `wait --extract code` and the MCP tools return.

## Tags

- Plus-address: `user+checkout@x` adds the tag `checkout`, on by default and per inbox.
- `X-Tags: a, b` adds tags.
- Rules per inbox: a [search query](api.md#search-language) plus the tags to add. Rules run at ingest in order, and editing a rule does not retag old mail.
- Users add and remove tags by hand. A tag name is lowercase, up to 64 characters, and a message has at most 32 tags.

## Retention

- Each inbox has a cap on message count (default 1,000) and age (default 7 days). Either can be off.
- After each commit and every minute, the retention task deletes the oldest messages over a cap. It works in batches, so a large purge never blocks ingest for long.
- Deleting is immediate and permanent. There is no trash.
- Space comes back through SQLite incremental vacuum, run when idle. Milestone 02 measures how big the batches should be.

## Release

- Release sends the stored raw message unchanged to a relay, to recipients the user picks (default: the original envelope recipients). Options: override `From`, add a `Subject` prefix, and an allowlist of recipient patterns that a release must pass.
- The relay is configured in `config.toml` (host, port, TLS mode, auth method, username) with the password from env or a file. There is one relay per instance in the first release.
- A release records who, when, to whom and the relay's answer on the message, and shows it in the reader.

## Chaos

- Per inbox, three triggers: MAIL FROM, RCPT TO and AUTH. Each has an SMTP code from 400 to 599 and a probability from 0 to 100.
- Chaos applies once the session knows its inbox. MAIL FROM and RCPT TO use the AUTH username. An `X-Inbox` header arrives too late for the session triggers and only affects storage.
- Chaos is off by default. An inbox with chaos on shows it in the sidebar, following the rule that only things needing attention get color.
