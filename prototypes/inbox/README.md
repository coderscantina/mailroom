# Inbox prototype

The approved inbox design from the 2026-11-29 rating rounds: a mail client list with unread dots, and a reader header with copy controls for the code and link. The rules are in [../../docs/design.md](../../docs/design.md#settled-rules).

Run it:

```sh
bun install
bun run dev
```

The inbox is at `/`. `/phone.html` frames it at phone width.

Milestones 03 and 04 port these components into `apps/web` and then delete this folder.
