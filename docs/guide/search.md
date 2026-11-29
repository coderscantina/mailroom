# Search language

One small language drives the search box, the `q` parameter of the API, `mailroom wait --query`, tag rules and the MCP tools. It works like Gmail's.

```sh
curl -s -G http://127.0.0.1:8025/api/messages --data-urlencode 'q=from:shop subject:reset is:unread'
```

## Words and phrases

- `reset` matches the word in the subject, an address, the text or the HTML text. Case and accents do not matter.
- `reset password` needs both words, in any order.
- `"reset your password"` needs the words next to each other, in order.
- `pass*` matches any word that starts with `pass`. A `*` works at the end of a word only, and not on `tag:` or other flags.
- A `-` in front negates: `-newsletter`, `-"unsubscribe now"`, `-tag:spam`. A `-` inside a word is part of it, so `e-mail` is one search.

## Fields

| Term | Matches |
| --- | --- |
| `from:alice@shop.test`, `from:shop.test` | name or address of the sender, so a domain matches every address at it |
| `to:bob` | any recipient: To, Cc, Bcc or envelope only |
| `cc:`, `bcc:` | the Cc header, or Bcc plus envelope-only recipients |
| `subject:"order confirmed"` | the subject |
| `inbox:shop` | the inbox |
| `tag:checkout` | the tag, exact |
| `message-id:abc@shop.test` | the `Message-ID`, brackets optional |
| `header:X-Mailer=Laravel` | a header with that value. `header:List-Unsubscribe` matches when it exists |
| `is:read`, `is:unread` | the read flag |
| `has:attachment`, `has:link`, `has:code`, `has:html` | at least one of it, or an HTML part |
| `after:`, `before:` | received at or after, received before |
| `larger:500k`, `smaller:2MB` | message size. Units are `b`, `k`/`kb`, `m`/`mb`, powers of 1,024 |

Quote a value that has spaces or a colon: `header:"List-Id=Shop news"`, `"https://shop.test"`. A word with an unknown field name, such as `form:alice`, is an error and not an empty result.

## And, or, grouping

- A space is AND. `OR` and `AND` count only in uppercase, and `or` is a plain word.
- `OR` binds tighter than AND, as in Gmail: `from:shop subject:reset OR subject:verify` is from shop and (reset or verify).
- Parentheses group: `(from:a OR from:b) -tag:spam`.

## Dates

`after:` includes the moment, `before:` excludes it.

| Form | Example |
| --- | --- |
| Date | `2026-11-28` |
| Date and time | `2026-11-28T14:30`, `2026-11-28T14:30:15` |
| With offset | `2026-11-28T14:30Z`, `2026-11-28T14:30+01:00` |
| Time today | `14:30` |
| How long ago | `30s`, `10m`, `2h`, `3d`, `1w` |
| Keyword | `today`, `yesterday` |

Times without an offset are in the zone you pass as `tz` (`Europe/Vienna` or `+01:00`, default `UTC`). The web app sends the browser's zone. `after:2026-11-28 before:2026-11-29` is the whole 28th.

## Examples

```text
to:ada@example.com subject:reset              the reset mail for one user
has:code -has:link                            a code and no links
is:unread has:attachment larger:1m            big unread mail with files
from:shop.test after:1h                       the last hour from one domain
(subject:verify OR subject:confirm) -tag:old
header:X-Mailer=Laravel after:today
```

With `wait`, the query narrows what counts: `mailroom wait --inbox shop --query 'to:ada@example.com subject:reset' --extract link`.

## Errors

A bad query answers 400 `invalid_query` with `details.position` (offset of the problem), `details.length` and `details.expected`, for example `from:` at position 5: expected a value. The web app underlines it.

The complete grammar and its test table are in the [API contract](../contracts/api.md#search-language).
