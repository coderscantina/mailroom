# 0009: V1Per code copied into Mailroom under MIT

Status: Adopted by Mike on 2026-11-29.

## Problem

V1Per is AGPL-3.0 and Mailroom is MIT. Some pieces Mailroom reuses exist only in V1Per: `scripts/release.sh`, the release workflow, and the SSE frames and client ([0007](0007-live-events.md)).

## Constraints

- Mike owns both repositories and can relicense his own code.
- Mailroom stays MIT ([0008](0008-distribution.md)).

## Choice

- Copy from Holocron (MIT) wherever both have the code.
- Copy the V1Per-only pieces into Mailroom under MIT. Record the V1Per path and revision in the commit message.
- V1Per itself stays AGPL-3.0.

## Rejected alternatives

- Holocron only, rewriting the V1Per pieces: slower milestones 03 and 10 for no licensing gain.

## Consequences

- Copied files carry no AGPL header. Kit license notices stay where Holocron keeps them.

## Affected contracts

[Development workflow](../development-workflow.md#copying-from-the-siblings), [0007](0007-live-events.md), milestones [03](../milestones/03-web-shell-and-api-export.md) and [10](../milestones/10-distribution.md).
