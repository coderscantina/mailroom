# 0007: Live updates over SSE with topics and cursors

Status: Adopted by Mike on 2026-11-28 (SSE in place of a websocket). The in-memory resume ring is a routine implementation choice that milestone 02 can revise from its measurements.

## Problem

The UI has to show new mail at once, and waits and MCP sessions need the same wake-up. Mailpit uses a websocket.

## Constraints

- No Mailpit compatibility is needed, so the websocket shape does not bind us.
- V1Per already has a tested topic log, SSE frames and a client that resumes with backoff.

## Choice

- SSE at `/api/events` with V1Per's topic and cursor scheme. Topics are listed in the [API contract](../contracts/api.md#live-events).
- In-process, a `tokio::broadcast` hub wakes SSE streams, waits and MCP sessions. Events go to a small in-memory ring per topic for resume, not to a SQLite table, because Mailroom has no multi-hour reconnects to serve. A cursor older than the ring gets `resync`.
- The client side is ported from V1Per `api/live.ts` and `useLive.ts`.

## Rejected alternatives

- A websocket: it needs its own reconnect logic, and SSE covers server-to-client.
- A persisted topic table like V1Per's: extra writes on every ingest for little gain on a local tool.

## Consequences

- The ring size per topic counts toward the memory budget and is measured in 02.
- V1Per's frames and client are copied under MIT per [0009](0009-v1per-relicensing.md).

## Affected contracts

[API contract](../contracts/api.md#live-events), milestones [03](../milestones/03-web-shell-and-api-export.md) and [04](../milestones/04-inbox-and-reader.md).
