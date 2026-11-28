# Milestone 01: Contracts, fixtures and sources

Completed on 2026-11-29 on branch `milestone/01`, in three tasks merged in this order: T1 sources, T3 API contract, T2 fixture corpus. No code was compiled; this milestone is contracts and data.

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| The contracts have no "settle in 01" left, and every settled rule is testable | `grep -rn "settle in 01" docs/contracts` finds nothing. The search language has a 45-row test table with 13 error cases ([api.md](../contracts/api.md#test-table)). The extraction rules are checked against all 45 fixtures ([t2 report](m01/t2-corpus.md)). |
| The fixture corpus has expectations for summary fields, parts, links with kinds, codes with confidence and tags | 45 `.eml` files with `.expect.json` in `fixtures/mail/`, schema version 1 in `fixtures/mail/README.md`. Every expectation parses. Sizes and sha256 values are computed from the committed bytes; `.gitattributes` keeps the CRLF files binary. |
| `sources/manifest.json` lists every reference with a revision and license, and caniemail allows embedding | Holocron, V1Per, Mailpit (tag v1.34.0, commit `55a30179`) and caniemail (`cb8109c3`, MIT) are pinned and checked with `git ls-remote` ([t1 report](m01/t1-sources.md)). caniemail's MIT license allows embedding with its notice. |

## Task reports

- [T1 sources](m01/t1-sources.md): revisions, the caniemail data layout (`_features/*.md` front matter, about 1 MB) and license.
- [T2 corpus](m01/t2-corpus.md): fixture list, method, borrowed Mailpit cases, open questions.
- [T3 API](m01/t3-api.md): search grammar, resources, errors, wait and assert, SSE events, MCP tools, crate versions checked on 2026-11-29.

## Integration fixes

- `Link.source` gained `header`, and `bcc` includes the Bcc header, so the API contract matches the corpus.
- Decision 0006 points to the MCP body caps in the API contract.

## Not verified

- Expectations come from a Python model of the rules, not from `mail-parser`.
- The framework fixtures are modelled on each framework's templates, not captured from running apps.
- Crate behavior (rmcp streamable HTTP, sqlx FTS5) is checked from documentation, not by building.
