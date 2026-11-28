# Mail fixture corpus

Synthetic `.eml` files, each with a `<name>.expect.json` that states what Mailroom must make of it. The rules behind every value are in the [mail model](../../docs/contracts/mail-model.md). Rust tests in `crates/mail` and `crates/store` load these pairs, so the schema below is a contract: changing a field name or meaning needs the same review as a contract change.

All data is invented. Domains are `example.com`, `example.test`, `acme.test`, `shop.example` and other reserved names. Every `.eml` uses CRLF line endings, as it arrives over SMTP. Keep it that way when editing: sizes and hashes are computed from the exact bytes.

## How a test uses a pair

1. Ingest the `.eml` bytes as a file would be ingested: no SMTP session, no envelope, no AUTH username, inbox `default` unless an `X-Inbox` header says otherwise, plus-address tags on, no tag rules.
2. Compare the result with the expectation. Every field is compared exactly. Lists keep their order.

## Schema

Version 1. Keys are `snake_case`. A value that does not exist is `null`, never a missing key.

```jsonc
{
  "schema": 1,
  "description": "What the fixture tests, in one or two sentences.",
  "summary": {
    "inbox": "default",
    "date": "2026-11-28T14:05:09Z",            // Date header in UTC, RFC 3339, or null
    "message_id": "abc@acme.test",              // without angle brackets, or null
    "from": { "name": "Acme", "address": "hello@acme.test" },   // or null
    "to": [ { "name": null, "address": "ada@example.com" } ],
    "cc": [], "bcc": [], "reply_to": [],
    "subject": "Reset Password Notification",   // decoded, "" when there is none
    "snippet": "first 200 characters of the text",
    "size": 3412,                               // bytes of the .eml file
    "attachment_count": 0,                      // attachments with inline false
    "has_html": true,
    "tags": ["checkout"],
    "link_count": 2,
    "code_count": 0
  },
  "body": { "text_part": "1", "html_part": "2" },   // part ids of the bodies, or null
  "parts": {                                    // the MIME tree, root first
    "part": "0",
    "content_type": "multipart/alternative",
    "charset": null,
    "disposition": null,                        // "inline", "attachment" or null
    "filename": null,
    "content_id": null,                         // without angle brackets
    "size": 2815,
    "sha256": null,                             // hex, for parts with a decoded body
    "children": [ /* the same shape */ ]
  },
  "attachments": [
    {
      "part": "2", "filename": "document.pdf", "content_type": "application/pdf",
      "content_id": null, "inline": false, "size": 430, "sha256": "92c4…"
    }
  ],
  "links": [
    { "url": "https://…", "text": "Reset Password", "source": "html", "kind": "reset", "primary": true }
  ],
  "codes": [
    { "value": "482913", "confidence": "high", "primary": true }
  ],
  "parse_error": null                          // or a defect code
}
```

Field rules, all defined in the mail model:

| Field | Meaning |
| --- | --- |
| `summary` | The [stored summary](../../docs/contracts/mail-model.md#stored-message) without `id`, `received_at` and `read`, which depend on the ingest and not on the bytes. |
| `parts[].part` | The [part id](../../docs/contracts/mail-model.md#parts-and-part-ids): dotted IMAP path, `0` for a multipart message root. |
| `parts[].content_type` | Lowercase `type/subtype` without parameters. `charset` is the declared parameter, lowercased. |
| `parts[].size` | Decoded bytes for a part with a body, the sum of the children for a multipart. |
| `attachments` | Every [attachment](../../docs/contracts/mail-model.md#bodies-and-attachments), in tree order. `size` and `sha256` are over the decoded bytes. |
| `links` | [Extracted links](../../docs/contracts/mail-model.md#links) in order. `text` is `""` for links that are not from HTML. `source` is `html`, `text` or `header`. |
| `codes` | [Extracted codes](../../docs/contracts/mail-model.md#codes) in order. |
| `parse_error` | `null`, or one of `missing_boundary`, `unterminated_multipart`, `invalid_base64`, `unknown_charset` ([parse errors](../../docs/contracts/mail-model.md#parse-errors)). |

## Adding a fixture

- Name it after what it tests, in kebab-case: `laravel-password-reset.eml`, `broken-unknown-charset.eml`.
- Keep it small and synthetic. A binary attachment can be a 1x1 PNG or a one-page PDF.
- Write the expectation from the rules in the mail model, not from what the parser returns. If they disagree, decide which one is wrong and fix that one.
- Compute `size` and `sha256` from the bytes, never by hand.
- List it in the [corpus report](../../docs/evidence/m01/t2-corpus.md).
