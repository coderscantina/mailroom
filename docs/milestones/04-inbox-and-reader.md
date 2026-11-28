# Milestone 04: Inbox and reader

## Outcome

A developer reads their test mail in the UI: a live list per inbox with search, and a reader with HTML, text, source, headers and attachments. Read state, delete and bulk actions work from the mouse and the keyboard. The demo seed shows it with realistic mail.

## Dependencies and ownership

Requires 02 and 03. Frontend owns the list and reader views. Integration owns the message endpoints, and Storage the queries behind them.

## Work

1. Add the endpoints: inbox messages with `q`, cross-inbox search, message detail with `latest`, raw, the sandboxed HTML, parts, the `PATCH` and `DELETE` bulk endpoints, and `POST /api/messages` ingest. Add the `message:<id>` topic.
2. Build the list: day-group rows, cursor paging with a virtual scroll, live insertion without layout shift, multi-select and bulk actions, and the search field with errors shown at their position.
3. Build the reader: the header, and tabs for HTML (sandboxed iframe, remote images on request, desktop and phone width toggle), Text, Source with highlighting, Headers, and Attachments with download and image previews. The Links and Checks tabs are present and disabled until 05 and 09.
4. Add the keyboard map from [design.md](../design.md#keyboard).
5. Add the inbox actions: mark all read, delete all, delete the inbox.
6. Port the list row and reader header from `prototypes/inbox`, following the [settled rules](../design.md#settled-rules), then delete `prototypes/inbox`.
7. Write `scripts/demo-seed` to send the demo mail over SMTP to three inboxes (password reset, OTP, receipt, a newsletter with images and a broken link, attachments, a German message), and fill in the AGENTS.md demo section.

## Acceptance criteria

- Every fixture renders in the reader with no console errors, and no script in an HTML message runs.
- A search from the 01 table returns the expected messages through the UI.
- New mail appears in the open list within one frame of the SSE event, with no flicker, and the selection stays put.
- Every action works by keyboard alone. Focus is visible and the help dialog lists the keys.
- Dark and light screenshots at the four widths on the demo data, and axe passes on the list and the reader.

## Evidence and handoff

The report goes to `docs/evidence/m04-inbox-and-reader.md`, with screenshots in `docs/evidence/m04/`. 05, 08 and 09 add tabs and actions to this reader.
