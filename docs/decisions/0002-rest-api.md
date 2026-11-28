# 0002: Resource REST API with generated OpenAPI and TS types

Status: Adopted by Mike on 2026-11-28 (REST resources, no Mailpit compatibility, no helper packages) and on 2026-11-29 (utoipa, without a spike).

## Problem

The UI, the CLI, the MCP tools, test suites in any language and plain curl all use the API. The siblings use Holocron's operation registry (`GET /api/queries/<name>`, `POST /api/commands/<name>`). Mailpit users know `/api/v1`.

## Constraints

- Mike chose resource REST over the registry, and no Mailpit API compatibility.
- No helper packages in the first release, so the OpenAPI document has to be good enough to generate clients from.
- Types stay single-sourced in Rust with a drift check in CI, as in the siblings.

## Choice

- Resources under `/api` as listed in the [API contract](../contracts/api.md#resources).
- Wire types live in `crates/api`. `ts-rs` exports the TypeScript the UI imports. The OpenAPI 3.1 document is generated from the same types and the route table, and served at `/api/openapi.json`.
- An `export-types` bin writes both outputs byte-stably. `export-types --check` fails CI on drift.
- Generator: `utoipa` with `utoipa-axum`, because routes and schemas are declared next to the handlers and it supports OpenAPI 3.1.

## Rejected alternatives

- Holocron's operation registry: consistent with the siblings, but awkward for curl and generated clients. Mike chose REST.
- A Mailpit `/api/v1` shim: Mike chose features over compatibility.
- A hand-written OpenAPI file: it drifts.
- `aide`: schemas derived from axum handler types, with fewer annotations but a smaller community. Mike picked utoipa without a spike.

## Consequences

- Holocron's `crates/protocol` export code is adapted rather than copied: the TS export and drift check carry over, and the operation macro does not.
- Error codes are an enum in `crates/api` and appear in the document.

## Affected contracts

[API contract](../contracts/api.md), milestones [01](../milestones/01-contracts-fixtures-and-sources.md) and [03](../milestones/03-web-shell-and-api-export.md).
