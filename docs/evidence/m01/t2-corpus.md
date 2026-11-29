# Milestone 01, task 2: fixture corpus and extraction rules

Done on 2026-11-29 on branch `task/01-t2-corpus`. Scope: work steps 2 and 3 of [milestone 01](../../milestones/01-contracts-fixtures-and-sources.md). The corpus is in `fixtures/mail/` with its schema in [the corpus README](../../../fixtures/mail/README.md), and the rules are in the [mail model](../../contracts/mail-model.md).

## Result

45 synthetic `.eml` files with one `.expect.json` each, 47 KB of mail in total. Each expectation holds the summary fields, the bodies, the parts tree with sizes and hashes, the attachments, the links with kind and primary flag, the codes with confidence and primary flag, the tags and `parse_error`.

The mail model has no "settle in 01" left. Settled there: part ids, body and attachment selection, charset and transfer decoding, four parse error codes, the HTML to text rule, link collection, kinds and primary, code candidates, exclusions, confidence and primary, tag and inbox name normalization, and the tag cap order.

## Fixtures

**Structure**

| Fixture | Covers |
| --- | --- |
| `plain-text` | 7bit text/plain, URLs next to `.` and `)` |
| `html-only` | text/html only, head and style removed, entities, image link alt text, skipped `mailto:`, `tel:`, relative and fragment links |
| `multipart-alternative` | text and HTML with the same link, `&amp;` in the href |
| `related-cid-images` | multipart/related around an alternative, two cid images, one without a disposition |
| `attachment-mixed-inline-and-pdf` | inline cid image and PDF attachment in multipart/mixed |
| `attachment-encoded-filenames` | RFC 2231 UTF-8 name, ISO-8859-1 continuations over a plain fallback, RFC 2047 `name` |
| `calendar-invite` | text/calendar alternative plus an `invite.ics` attachment |
| `nested-message-rfc822` | a forwarded message: tree ids `2` and `2.1`, inner links not extracted |
| `minimal-headers` | no Date, Message-ID, Subject or Content-Type, an empty group, a Bcc header |

**Encodings**

| Fixture | Covers |
| --- | --- |
| `quoted-printable-soft-breaks` | German QP text and HTML, a soft break inside a long URL, `=3D` |
| `base64-text` | base64 UTF-8 text with an emoji |
| `8bit-utf8` | 8bit body, raw UTF-8 Subject and From name |
| `charset-iso-8859-1` | 8bit ISO-8859-1 body, Q-encoded ISO-8859-1 subject |
| `charset-windows-1252` | QP windows-1252 HTML with €, „ “ and – |
| `charset-shift-jis` | base64 Shift_JIS body, B-encoded Shift_JIS subject and name, a reset link found by path |
| `rfc2047-headers` | encoded words in From, To, Cc, a folded subject of adjacent B and Q words |

**Broken MIME**

| Fixture | `parse_error` |
| --- | --- |
| `broken-missing-end-boundary` | `unterminated_multipart` |
| `broken-unknown-charset` | `unknown_charset`, body decoded as UTF-8 |
| `broken-truncated-base64` | `invalid_base64`, found before the missing end boundary |
| `broken-multipart-without-boundary` | `missing_boundary`, stored as text/plain |

**Framework output**

| Fixture | Flow | Language |
| --- | --- | --- |
| `laravel-password-reset` | reset, markdown mail with subcopy and `[url](url)` text | en |
| `laravel-verify-email-de` | verify, signed URL | de |
| `laravel-login-code` | OTP in a panel table | en |
| `symfony-reset-password-de` | reset, anchor text is the URL | de |
| `symfony-verify-email` | verify, signed query | en |
| `symfony-receipt-de` | receipt, no codes | de |
| `rails-devise-confirmation` | verify, HTML only | en |
| `rails-devise-reset-password-de` | reset | de |
| `rails-magic-link` | magic, token in the path | en |
| `django-password-reset` | reset, text only, kind from the path | en |
| `django-allauth-verify-de` | verify, text only | de |
| `django-allauth-login-code-de` | OTP, alphanumeric `K7F29Q` | de |
| `nodemailer-otp` | OTP grouped as `482 913` | en |
| `code-in-html-table-de` | OTP in its own table cell, a customer number in the next | de |
| `nodemailer-magic-link-de` | magic, "Jetzt anmelden" | de |
| `nodemailer-receipt` | receipt, no codes | en |

**Extraction edge cases and tags**

| Fixture | Covers |
| --- | --- |
| `order-number-not-code` | code and order number in one sentence, `Order #10042` |
| `otp-low-confidence` | context on the next line only, so `low`, still primary |
| `tracking-redirect-links` | click-tracking redirects kept as sent, kind from anchor text, a 1x1 pixel |
| `newsletter-list-unsubscribe` | `List-Unsubscribe` with mailto and https, One-Click, a header-only link with source `header` |
| `duplicate-links` | repeats across HTML and text, unsubscribe only through the header, `https://example.com` and `https://example.com/` distinct |
| `url-only-in-text` | a URL only in the text alternative |
| `welcome-links-without-token` | "Reset it here" and "Log in" without a token stay `other` |
| `plus-address-tags` | plus tags from To, Cc and Bcc, two tags in one address, none from From |
| `x-tags-and-x-inbox` | `X-Inbox` normalization, two X-Tags headers, the 32 tag cap |

**Code gaps closed in milestone 05** (decided by Mike on 2026-11-29)

| Fixture | Covers |
| --- | --- |
| `code-in-subject-only` | a code only in the subject |
| `otp-fr` | French "code", `commande n°` and the year after `novembre` dropped |
| `otp-es` | Spanish "código", `pedido` and the year after `noviembre` dropped |
| `otp-it` | Italian "codice", `ordine` and the year after `novembre` dropped |
| `lowercase-code` | lowercase `a7k2q9` next to "code", a letter-only word and a far lowercase id dropped |

The receipts and the shipping notice hold the numbers that must not become codes: order, customer and invoice numbers, dates in three formats, prices, phone numbers, a 20-digit tracking number, a postcode and voucher codes.

## How the expectations were made and checked

1. A scratch Python 3.15 script (stdlib only, run outside the repo, deleted afterwards) built each `.eml` from explicit headers, boundaries and encodings with CRLF line endings. Attachments are a 1x1 PNG, a 1x1 GIF, a small valid PDF per file and an iCalendar file.
2. For each fixture the script held a hand-written intent: the link URLs and kinds, the code values and confidences, the tags, the attachment count, `parse_error`, and for the encoding fixtures the decoded subject, names or snippet.
3. A second scratch module implemented the mail model rules as written: its own MIME splitter, part numbering, lenient base64, WHATWG charset labels, the HTML to text rule, and the link, code and tag rules. It computed every expectation field, including sizes and sha256 values from the decoded bytes.
4. The script compared the computed values with the intent and wrote the files only from computed values. Two fixtures disagreed on the first run:
   - `symfony-receipt-de`: "Gutscheincode für Ihren nächsten Einkauf: WINTER25" gave a low code because "Gutscheincode" contains "code". The rule was wrong. Fixed in the mail model: a word that starts with an exclusion keyword is never a context word.
   - `attachment-encoded-filenames`: the reference picked the plain `filename` over the RFC 2231 `filename*`. The reference was wrong (Mailpit's "extended beats plain" case), and the rule now says so explicitly.
5. The part trees, snippets and bodies of all 45 were then read by hand against the rules.

Checks: `python3 -m json.tool` parses every `.expect.json`, every `.eml` has only CRLF line breaks, and the kickoff link check prints nothing.

## Borrowed from Mailpit

From Mailpit v1.34.0 (MIT), cases only, no code:

- `internal/storage/testdata/mixed-attachment.eml` and `inline-attachment.eml`: the inline versus attachment split, reused nearly verbatim as `attachment-mixed-inline-and-pdf` with a real PDF.
- `internal/storage/messages_test.go`, the unparsable message cases: a multipart without a boundary. Mailpit rejects it with 554. Mailroom stores it with `missing_boundary`.
- `internal/mimeparser/mimeparser_test.go`, attachment file names: RFC 2231 ISO-8859-1, continuations and "extended beats plain".
- `internal/storage/testdata/tags.eml` and `tags_limit_test.go`: plus-address tags across To, Cc and Bcc, several tags in one address, and the cap keeping plus-address tags before X-Tags. Mailroom differs on purpose: the From address adds no tag.
- `internal/tools/snippets_test.go`: invisible characters such as U+FEFF removed from the snippet. Mailroom prefers the text body for the snippet where Mailpit prefers the HTML.

## Open questions

- The `v1.34.0` tag in the Mailpit clone points at commit `55a30179`, not the `1f9bc21b` in `sources/manifest.json`. The manifest owner should confirm the commit.
- `Link.source` in the [API contract](../../contracts/api.md) allows `html` and `text`. The corpus also uses `header` for a `List-Unsubscribe` URL that is not in a body. The API contract should add it.
- Codes in the subject only, lowercase codes and codes in other languages (the Shift_JIS fixture has no code on purpose) are not found. Worth revisiting once milestone 05 runs the corpus against real mail.
- The corpus is checked against a Python reference, not against `mail-parser`. Milestone 02 will find out where the crate's defaults differ, for example in charset labels, body selection and filename decoding, and must adapt the code to the contract, not the expectations to the crate.

## Not verified

- No Rust code exists, so no expectation has been run through Mailroom itself.
- The framework fixtures are written from the frameworks' templates as of late 2026, not captured from running apps.
