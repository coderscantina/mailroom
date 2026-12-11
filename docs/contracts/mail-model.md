# Mail model

This contract owns what happens to a message from the SMTP session to deletion: inbox routing, parsing, the stored summary, extraction, tags and retention. The [API contract](api.md) owns how clients see it. Milestone 01 settled the open rules on 2026-11-29, and the [fixture corpus](../../fixtures/mail/README.md) holds one expected result per rule.

## Ingest

1. The SMTP session collects envelope sender, recipients, the AUTH username, the client address and the HELO name.
2. DATA streams into a buffer capped by the size limit (default 25 MB, `--max-message-size`). Over the limit, the server answers 552 and keeps nothing.
3. The message is parsed once, its summary, search text, extraction results and tags are built, and the raw bytes are compressed.
4. The writer commits it. Only then does the server answer 250 with the message id. A message is either fully stored or not stored at all.
5. After the commit, the hub wakes SSE streams and waits for that inbox.

A disk below the reserve, or an ingest queue that is full, answers 452 so the sender retries. Parsing never rejects a message: broken MIME is parsed as far as it goes and stored with its raw bytes and a [`parse_error`](#parse-errors).

A session ends early in three cases. A command line over 4,096 bytes answers 500 and closes. A line that starts with an HTTP method (`GET`, `POST`, `PUT`, `HEAD`, `OPTIONS`, `PATCH`, `DELETE`, `CONNECT`, `TRACE`) answers 554 and closes, so a web page that posts to the SMTP port cannot run the lines of its body as commands. With an auth file, the tenth wrong login of a session answers 421 and closes.

`ingest` and `POST /api/messages` have no SMTP session. There, the envelope recipients are empty and the recipient list comes from the headers alone. The fixture corpus is ingested this way.

## Inbox routing

- An inbox name is lowercase `[a-z0-9][a-z0-9-_.]{0,62}`. Names are normalized on the way in: trimmed and lowercased, every other character replaced by `-`, leading `-`, `.` and `_` removed, then cut to 63 characters. A name that normalizes to nothing falls back to the next source.
- Order: an `X-Inbox` header if present, then the SMTP AUTH username, then `default`. `X-Inbox: Shop Frontend` routes to `shop-frontend`.
- With an SMTP auth file, the username comes from the file entry. An entry may name a different inbox than its username.
- The auth file (`--smtp-auth-file`) has one entry per line, `username:hash` or `username:hash:inbox`. The hash is bcrypt as `htpasswd -nB` writes it, or `{PLAIN}` followed by the password. CRAM-MD5 signs its challenge with the password, so only `{PLAIN}` entries can answer it. Empty lines and lines starting with `#` are skipped, and a `{PLAIN}` password cannot hold a `:`. With a file, MAIL FROM without a login answers 530 and wrong credentials 535. PLAIN and LOGIN answer 538 outside TLS unless `--smtp-auth-allow-insecure` is set.
- An unknown inbox name creates the inbox with the default settings. Deleting an inbox deletes its messages. The next message to that name creates it again.
- Sendmail mode and `ingest` take `--inbox`, defaulting to `default`.

## Stored message

The summary each list shows: id (ULID, sortable by arrival), inbox, received at, `Date` header, `Message-ID`, from, to, cc, bcc, reply-to, subject, snippet, size, attachment count, `has_html`, read flag, tags, and link and code counts.

- **Date**: the `Date` header converted to UTC, or null when it is missing or does not parse.
- **Message-ID**: trimmed, without the angle brackets, or null.
- **Addresses**: each one is a name (null when there is none) and an address as written. Groups are flattened, so `undisclosed-recipients:;` gives an empty list. bcc is the `Bcc` header followed by envelope recipients that are in none of To, Cc and Bcc.
- **Subject**: decoded, unfolded and trimmed, `""` when there is none.
- **Header decoding**: RFC 2047 encoded words are decoded, and the whitespace between two adjacent encoded words is dropped. Raw 8-bit header bytes (SMTPUTF8) are read as UTF-8, invalid sequences replaced by U+FFFD. Charset labels resolve as in [bodies](#bodies-and-attachments).
- **Snippet**: the [text lines](#text-for-search-and-extraction) of the text body joined by single spaces, or those of the HTML body when the text body is missing or has no text, cut to the first 200 Unicode scalar values. No ellipsis.
- **Size**: the raw message in bytes.
- **Attachment count**: the attachments whose `inline` is false.
- **`has_html`**: the message has an HTML body.

The detail adds the text and HTML bodies, the full header list, the parts tree with attachments, the envelope, the SMTP username, the client address, the extraction results and `parse_error`. Parts are cut from the raw message on read. Nothing beyond the summary, the search text and the extraction results is stored twice.

The search index (FTS5) has the columns `subject`, `from`, `to`, `cc`, `bcc`, `text` (the text body), `html_text` (the text lines of the HTML body) and `headers` (each header but the trace headers as `Name: value`, decoded). The [search language](api.md#search-language) says which term reads which column.

### Parts and part ids

A part id is the part's dotted MIME path as in IMAP:

- A single-part message is one part, `1`.
- The children of a multipart message root are `1`, `2`, `3`. The root itself is `0` in the parts tree. It has no body of its own and `GET /api/messages/{id}/parts/0` is `not_found`.
- The children of a nested multipart `2` are `2.1`, `2.2`.
- A `message/rfc822` part `2` has one child, the embedded message's root, numbered by the same rules with `2` as prefix: `2.1` when it is single-part, `2.0` with children `2.1`, `2.2` when it is multipart.

Each part in the tree has its id, the lowercase `type/subtype`, the declared charset (lowercased), the disposition (`inline`, `attachment` or none), the file name, the content id without angle brackets, the size, the sha256 of its decoded bytes when it has a body, and its children.

- A part without `Content-Type` is `text/plain` with no charset.
- The size of a part with a body is its decoded byte count, after the transfer encoding and before any charset conversion. A multipart's size is the sum of its children's sizes. A `message/rfc822` part's size is the byte count of the embedded message.
- The file name is the `Content-Disposition` `filename`, RFC 2231 decoded (charset, continuations), with an extended `filename*` winning over a plain `filename`. Without one, the `Content-Type` `name` parameter, RFC 2047 decoded.
- The line break before a boundary delimiter belongs to the delimiter, not to the part.

### Bodies and attachments

The text body is the first `text/plain` leaf in tree order that has no `attachment` disposition and no file name, and the HTML body the first such `text/html` leaf. The search stops at `message/rfc822` parts: an embedded message's parts are never bodies or attachments of the outer message.

Every other leaf is an attachment, and so is each `message/rfc822` part as a whole. An attachment carries its part id, file name, content type, content id, size, sha256 and `inline`. `inline` is true when the part has a content id and its disposition is not `attachment`. Images referenced by `cid:` are inline this way, and a calendar part or a PDF without a content id counts as an attachment.

A body is decoded with the charset label from its `Content-Type`, resolved by the WHATWG Encoding Standard (`encoding_rs::Encoding::for_label`), so `us-ascii` and `iso-8859-1` decode as windows-1252. A body without a charset and a body with an unknown label decode as UTF-8. Invalid sequences become U+FFFD. `<meta charset>` in HTML is ignored.

Transfer encodings: `base64` ignores whitespace, decodes every complete group of four, decodes a trailing group of two or three characters to one or two bytes and drops a trailing single character. `quoted-printable` follows RFC 2045 with soft line breaks. `7bit`, `8bit`, `binary` and anything else pass the bytes through.

### Parse errors

`parse_error` is null or the code of the first defect found. The search is depth first in document order: a leaf is checked for its charset and then its transfer encoding, a multipart is checked for its closing delimiter after its children.

| Code | Defect | What the parser does |
| --- | --- | --- |
| `missing_boundary` | A `multipart/*` part without a `boundary` parameter | Treats the part as `text/plain` with no charset |
| `unterminated_multipart` | A multipart body ends without its closing delimiter | Ends the last child at the end of the input |
| `invalid_base64` | A base64 body has characters outside the alphabet, or its length without whitespace is not a multiple of four | Decodes it leniently as above |
| `unknown_charset` | The text or HTML body names a charset label the Encoding Standard does not know | Decodes it as UTF-8 |

Other oddities parse without an error.

## Text for search and extraction

Links, codes, the snippet and the `html_text` search column work on text lines.

- **Text body**: line breaks are normalized to LF.
- **HTML body**: the elements `head`, `title`, `style` and `script` are removed with their content, and comments are removed. A line break is put at the start and end tag of each of `address article aside blockquote br center dd div dl dt figcaption figure footer form h1 h2 h3 h4 h5 h6 header hr li main nav ol p pre section table tbody td tfoot th thead tr ul`. Other tags are removed without a trace, and character references are decoded.
- Then, for both: the characters U+200B, U+200C, U+200D, U+2060, U+FEFF and U+034F are removed, every run of Unicode whitespace in a line becomes one space, lines are trimmed and empty lines are dropped.

This text is for the index and the extractors. The [MCP body rendering](api.md) for agents is a separate format.

## Extraction

Every message gets its links and one-time codes extracted at ingest, so tests and agents can ask for them without parsing HTML. Extraction reads the text body, the HTML body and the `List-Unsubscribe` header of the outer message only.

### Links

**Collection**, in this order:

1. **html**: the `href` of each `<a>` element in the HTML body, in document order. The value has its character references decoded and its ASCII whitespace trimmed. Only `http` and `https` URLs, scheme case-insensitive, are kept: `mailto:`, `tel:`, `cid:`, fragments and relative URLs are skipped. The anchor text is the element's text with whitespace collapsed and trimmed. When that is empty, it is the `alt` of the first `<img>` inside, collapsed the same way. An `<a>` that is not closed ends at the next `<a>` or at the end of the document.
2. **text**: URLs in the text lines of the text body, then in the text lines of the HTML body. A URL matches `https?://[^\s<>"\[\]]+`, case-insensitive. Then, until nothing changes, a trailing `.` `,` `;` `:` `!` `?` or `'` is removed, and a trailing `)` is removed when the URL holds more `)` than `(`. So `[url](url)` in Markdown-style text gives the URL twice, and `(see https://x.test/a)` gives `https://x.test/a`.
3. **header**: each `http` or `https` URI in angle brackets in `List-Unsubscribe`. `mailto:` URIs are skipped.

**Normalization**: a URL is kept exactly as sent after the steps above. No case change, no percent decoding, no trailing slash added or removed, no unwrapping of tracking redirects. Duplicates are removed by exact string match, keeping the first occurrence with its anchor text and source. Links from text and header sources have the text `""`.

**Kind**: each link gets one of `unsubscribe`, `reset`, `verify`, `magic` or `other`, by the first rule that matches:

1. Its URL is one of the `List-Unsubscribe` URLs: `unsubscribe`.
2. Its anchor text contains a keyword of a kind, checked in the order of the table. Matching is on the lowercased text, and a keyword matches at the start of a word: at the start of the text or after a character that is not a letter or digit. A keyword may continue into a longer word, so `verif` matches "verification".
3. Its path and query (lowercased, `path?query`, without scheme and host) contain a URL keyword of a kind as a plain substring, checked in the order of the table.
4. Otherwise `other`.

A link counts as `reset`, `verify` or `magic` only when its URL carries a token: a non-empty query, or a path segment of at least 16 characters. Without one, the checks for those kinds are skipped and the next kind is tried. `unsubscribe` needs no token. A link whose lowercased anchor text or path and query contain `newsletter`, `subscrib` or `abonn` signs up for a list and is never `magic`: "Newsletter-Anmeldung" is `other`, "Newsletter-Anmeldung bestätigen" is `verify`.

| Kind | Anchor keywords (English, German) | URL keywords |
| --- | --- | --- |
| `unsubscribe` | `unsubscrib`, `opt out`, `opt-out`, `abmeld`, `abbestell`, `austragen` | `unsub`, `opt-out`, `optout`, `abmeld`, `abbestell` |
| `reset` | `reset`, `new password`, `change password`, `set password`, `zurücksetz`, `neues passwort`, `passwort ändern`, `kennwort ändern`, `passwort festlegen` | `reset`, `password`, `passwort`, `kennwort` |
| `verify` | `verif`, `confirm`, `activat`, `bestätig`, `aktivier` | `verif`, `confirm`, `activat`, `bestaetig`, `aktivier` |
| `magic` | `sign in`, `sign-in`, `signin`, `log in`, `log-in`, `login`, `magic link`, `anmeld`, `einlogg` | `magic`, `login`, `log-in`, `signin`, `sign-in`, `sign_in`, `anmeld` |

So a tracked link `https://click.mailer.example/ls/click?upn=…` with the anchor "Reset your password" is `reset`, while "Reset it here" pointing at `/forgot-password` is `other`.

**Primary**: the first link in the list whose kind is `verify`, `reset` or `magic`. A message has at most one primary link, and none when it has no such link.

### Codes

**Sources**: the text lines of the text body, then those of the HTML body, then the subject as one line. Before scanning, every URL found by the text link rule is replaced by a space, so tokens inside URLs never count.

**Words** are runs of Unicode letters and digits. Word lists below match the lowercased word.

**Candidates** in a line, left to right, the first alternative that matches at a position:

1. Two digit groups of 3 or 4 joined by one space or hyphen: `482 913`, `482-913`. The value drops the separator.
2. 4 to 10 digits: `482913`.
3. 4 to 10 characters of `A-Z` and `0-9` with at least one letter and one digit: `K7F29Q`.
4. 4 to 10 characters of `a-z` and `0-9` with at least one letter and one digit: `a7k2q9`. It is kept only with `high` confidence from a context word on its own line, see below. Letters alone and mixed case are never candidates.

A candidate is dropped when any of these holds:

- The character before it is a letter, a digit or one of `- / _ . + # @ = & % $ € £`, or a `:` right after a digit.
- The character after it is a letter, a digit or one of `- / _ @ % €`, or a `.` `,` `:` followed by a digit. This drops dates like `28.11.2026` and `2026-11-28`, times and prices.
- It is numeric and is directly preceded by a digit and a space, or directly followed by a space and a digit. This drops phone numbers like `+49 30 1234567`.
- One of the two words before it in the source, across line breaks, starts with an exclusion keyword: `order`, `invoice`, `receipt`, `rechnung`, `bestell`, `auftrag`, `kunden`, `customer`, `account`, `konto`, `ticket`, `tracking`, `sendung`, `ref`, `tel`, `phone`, `fax`, `mobil`, `voucher`, `coupon`, `promo`, `gutschein`, `rabatt`, `discount`, `iban`, `postal`; French `commande`, `factur`, `reçu`, `compte`, `client`, `tél`, `suivi`, `colis`, `remise`, `réduc`; Spanish `pedido`, `recibo`, `cuenta`, `seguimiento`, `envío`, `envio`, `cupón`, `cupon`, `descuento`; Italian `ordine`, `fattur`, `ricevut`, `conto`, `spedizion`, `sconto`, `buono`. This drops `Order #10042`, `Bestellnummer: 100423`, `commande n° 100423` and `promo code SAVE15NOW`.
- It is exactly four digits and one of the two words before it is a month name (English, German, French, Spanish or Italian, in full or abbreviated, plus `sept`) or `copyright`, or the first character before it that is not whitespace is `©`. This drops the year in `November 28, 2026`, `28 de noviembre de 2026` and `© 2026 Example`.

**Context words** are words that end with `code` or `codes` (code, passcode, Bestätigungscode, Anmeldecode, French code, but not "Coder"), words that contain `códig` or `codig` (Spanish código) or `codic` (Italian codice), the words `otp`, `otps`, `pin`, `tan`, `token`, `2fa` and `mfa`, and words starting with `einmal` (Einmalpasswort). A word that starts with an exclusion keyword is never a context word, so "Gutscheincode" gives no context. The candidate's own words do not count.

**Confidence**:

- `high` when a context word is on the same line with at most three words between it and the candidate, before or after ("Your code is 482913", "Ihr Code lautet: 482913", "482913 is your code"), or when the candidate is the whole line and a context word is on one of the two lines before it (a code in its own paragraph or table cell).
- `low` when a context word is on the same line at any distance, or on one of the two lines before or after.
- Otherwise the candidate is not a code.
- A lowercase candidate is a code only when it is `high` through a context word on its own line ("Your code is a7k2q9"). Above or below its line, or further away, it is not a code.

**Normalization**: codes are listed in order of first occurrence, text body before HTML body. Duplicates by value are merged: the code keeps its first position and the highest confidence of its occurrences.

**Primary**: the first `high` code, or the first code when none is `high`. `wait --extract code` and the MCP tools return it.

Known limits, on purpose for the first release: codes in other languages without one of the context words above, letter-only and mixed-case codes, lowercase codes without a context word on their line, and codes split by more than one separator are not found. Link kind keywords are still English and German only.

## Tags

- **Plus-address**, on by default and per inbox: the recipients are To, Cc and Bcc in header order, then envelope recipients that are in none of them. Each `+` segment of a recipient's local part after the first `+` is a tag, so `qa+smoke+eu@x` adds `smoke` and `eu`. The sender's address adds nothing.
- `X-Tags: a, b` adds tags, split at commas. Every `X-Tags` header counts, in order.
- Rules per inbox: a [search query](api.md#search-language) plus the tags to add. Rules run at ingest in order, after the tags above, and editing a rule does not retag old mail.
- Users add and remove tags by hand.
- A tag name is normalized like an inbox name, with the allowed set `[a-z0-9._-]` and a cut at 64 characters: trimmed, lowercased, other characters replaced by `-`, leading `-`, `.` and `_` removed. `nightly build` becomes `nightly-build`. A name that is empty after this is dropped.
- Duplicates are dropped, keeping the first. A message has at most 32 tags. At ingest the first 32 in the order plus-address, `X-Tags`, rules are kept and the rest dropped. A manual change that would go over 32 is refused.

## Retention

- Each inbox has a cap on message count (default 1,000) and age (default 7 days). Either can be off.
- After each commit and every minute, the retention task deletes the oldest messages over a cap. It works in batches, so a large purge never blocks ingest for long.
- Deleting is immediate and permanent. There is no trash.
- Space comes back through SQLite incremental vacuum, run when idle. Milestone 02 measures how big the batches should be.

## Release

- Release sends the stored raw message unchanged to a relay, to recipients the user picks (default: the original envelope recipients). Options: override `From`, add a `Subject` prefix, and an allowlist of recipient patterns that a release must pass. An empty allowlist blocks every release; `*` allows any recipient (Mike, 2026-11-29).
- The relay is configured in `config.toml` (host, port, TLS mode, auth method, username) with the password from env or a file. There is one relay per instance in the first release.
- A release records when, to whom and the relay's answer on the message, and shows it in the reader. There are no user accounts, so there is no "who".
- The whole conversation with the relay has 30 s, the connect included. A relay that does not finish in time counts as a failed release with that as its answer.

## Chaos

- Per inbox, three triggers: MAIL FROM, RCPT TO and AUTH. Each has an SMTP code from 400 to 599 and a probability from 0 to 100.
- Chaos applies once the session knows its inbox. MAIL FROM and RCPT TO use the AUTH username. An `X-Inbox` header arrives too late for the session triggers and only affects storage.
- Chaos is off by default. An inbox with chaos on shows it in the sidebar, following the rule that only things needing attention get color.
- A session without a login belongs to `default`, so its triggers apply to it. A trigger at 0 percent is stored and counts as off.
- The AUTH trigger is rolled after the credentials passed, so a wrong password is 535 with or without chaos. A trigger that fires answers `<code> <class>.0.0 Chaos: this inbox fails this command on purpose`, and the command has no effect: a failed MAIL FROM leaves no sender, a failed RCPT TO adds no recipient.
- A change applies from the next SMTP command, also in sessions that are already open.
