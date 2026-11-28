# Milestone 01: Contracts, fixtures and sources

## Outcome

Every rule marked "settle in 01" in the contracts is decided and written down. A synthetic MIME fixture corpus with expected results exists. The references are pinned, so 02 and 03 can start in parallel without guessing.

## Dependencies and ownership

Requires nothing. Integration owns `sources/`, `docs/contracts/` and `fixtures/`, with Mail settling extraction and Storage settling search.

## Work

1. Pin the sources in `sources/manifest.json`: confirm the Holocron, V1Per and Mailpit revisions, and add caniemail with its revision, license and the data file Mailroom uses. Clone them into the ignored `.sources/`.
2. Build the fixture corpus in `fixtures/mail/`: about 40 synthetic `.eml` files with a `.expect.json` each. Cover plain text, HTML-only, multipart/alternative, related with cid images, attachments, nested message/rfc822, the encodings (quoted-printable, base64, 8bit, non-UTF-8 charsets, RFC 2047 headers), broken MIME, and real-world shapes (Laravel, Symfony, Rails, Django and Nodemailer output for password reset, verification, OTP, magic link and receipt), all in English and German. Borrow cases from Mailpit's tests, not its code.
3. Settle the extraction rules in the [mail model](../contracts/mail-model.md#extraction): link `kind` rules and code patterns with confidence, measured against the corpus expectations.
4. Settle the search grammar in the [API contract](../contracts/api.md#search-language): a written grammar and a table of queries and their meaning, used later as tests.
5. Settle the resource list, the `assert` expect forms and the MCP tool names, and their body caps for agents.
6. Confirm crate choices for MIME (`mail-parser`), SMTP (a hand-written state machine on tokio or an existing crate), TLS and embedding. Check each one's current version and maintenance status. Record any surprise as a decision.

## Acceptance criteria

- The contracts have no "settle in 01" left, and every settled rule is testable.
- The fixture corpus has expectations for summary fields, parts, links with kinds, codes with confidence, and tags.
- `sources/manifest.json` lists every reference with a revision and license, and the caniemail license allows redistribution of the data in the binary.

## Evidence and handoff

The report goes to `docs/evidence/m01-contracts-fixtures-and-sources.md`. 02 consumes the corpus and search grammar, 03 the resource list, 05 the extraction rules.
