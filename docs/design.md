# Design rules

Mailroom's web app follows Holocron's Kit and v2 design documents and V1Per's design rules (see [References](README.md#references)). This file holds what is specific to Mailroom. Where they differ, this file wins.

## Defaults

Agreed at kickoff on 2026-11-28.

- Dark first. Design and review in dark, then check light for real. README and marketing screenshots are dark.
- Check every changed screen at 1440, 1024, 768 and 390px.
- Kit components on reka-ui, the Holocron oklch gray ramp, accent presets and shell tokens (`--shell-*`, `--table-row`), and the same radii (control 10, panel 14, canvas 18).
- One 14px body size for labels, values, hints, errors and list rows, as in V1Per. Muted color sets a hint apart, not a smaller font.
- There are no accounts. Color mode, accent, density, pane widths and the reader's default tab are kept in browser storage.
- Desktop feel: chrome does not select text. Subjects, addresses, headers, source, codes and links do.

## Layout

- Holocron's frame holds one inset canvas. Inside it are three panes: the sidebar (inboxes, then tags, with unread counts), the message list and the reader. The sidebar and list widths can be resized and are remembered.
- Under 1024px the sidebar becomes a drawer. Under 768px the list and the reader become two steps with a back action.
- The list rows follow the [settled list rule](#inbox-list-and-unread-rows).
- The reader header shows the subject, from, to, the time, tags and actions (release, delete, raw). Tabs: HTML, Text, Source, Headers, Attachments, Links and codes, Checks. A tab that has nothing to show is disabled, not hidden, so tab positions do not shift between messages.
- The search field sits above the list and is in scope for the current inbox. `inbox:` in the query widens it.

## Keyboard

The scoped shortcut registry from Holocron. The help dialog (`?`) lists every key.

- `j`, `k` next and previous message. `Enter` opens it on narrow widths.
- `/` focuses search. `Escape` clears it and leaves the field.
- `g` then `i` jumps to an inbox through the command palette.
- `e` or `Delete` deletes, `u` toggles read, `t` edits tags, `c` copies the primary code, `l` copies the primary link.
- `1` to `7` switch reader tabs. `mod+k` opens the command palette.

## Healthy is quiet

- A new message slides into the list with no flash or toast. The inbox count updates.
- Color is reserved for what needs attention: a failed check, chaos switched on, a failed release, a parse error.
- The HTML check shows a score and the failing features. A passing check is a check mark.
- The HTML score is a hint, since caniemail weighs every client equally (2026-11-29). Only broken links take warning ink in the reader header; a low score shows there as quiet text such as "HTML 74".

## Settled rules

The `design-variants` skill adds rules here with the date and the rejected variants.

### Inbox list and unread rows

Settled on 2026-11-29 over two rounds of variants. Round 1 scores: layout 9, list 9. Round 2 scores: unread row 10, list 8, layout 8, phone 9.

- The layout is the mail client: sidebar, list, reader. A row has three lines: the sender and the time, then the subject with its markers (attachment, code, link, a warning for a failed check), then a muted snippet. Rows are grouped by day.
- An unread row is bold and carries a 6px accent dot in a 16px left gutter. The row text stays aligned with the day labels. A read row steps back by dimming its sender and subject to 70% opacity. The time and snippet keep their muted ink, because dimming them too fails WCAG AA contrast in both themes (found by axe in milestone 04, 2026-11-29). A selected row is always at full opacity, on the gray tint.
- On a phone, the list and the reader are two steps, with a back action.
- Rejected:
  - B, a dense one-line table at 40px (round 1, 6 on every item). It held more mail but read worse.
  - C, rows that lead with the subject and recipient and carry the code as a chip (round 1, 7). No note was given; A was preferred.
  - Bold-only unread with no dot. The note on A's unread row was "Opacity and dot". This replaces the kickoff default "unread rows are bold, with no colored dot".

### Reader header

Settled on 2026-11-29 in round 3, with reader header 8 and reader pane 8.

- The mail client header: the subject with actions, then From and To in a label grid. The time sits right of From. The inbox (folder icon) and the tags sit right of To.
- Below that is one row of filled copy controls (`bg-fill`, control radius, 32px high). The first is "Code" plus the code in monospace semibold. The second is the link kind plus a truncated host and path, with a separate open button. Clicking a control copies its value, and its icon turns into a check for a moment. The check status ends the row on the right as quiet text, "Checks pass", or in warning ink with the failing score.
- Copy and open icons are muted and turn to primary ink on hover. They never use the accent.
- A message with no code or link leaves that control out. It shows no empty placeholder.
- On a phone (round 4, 9), the code control and the check status share the first line, and the link control takes its own full-width line below.
- Rejected:
  - C's facts strip in a bordered box with label-over-value cells (round 1, 7, note "Integrate in mail client"). The same strip under A's meta in round 2 scored 5, with the note "Ugly, make it better".
  - Code and Link as more rows of the From and To grid (round 3, 5).
  - Code and link as large figures with labels below, under a hairline (round 3, 5).

### Sidebar, empty inbox and logo

Settled on 2026-11-29 over two rating rounds (wave 2, then wave 4 with sidebar 9, empty phone 9, logo C 9).

- Sidebar rows are 28px high (26px in compact density), with 14px text. Wave 2 rated the taller rows 7 with the note "make it more compact".
- An empty inbox shows how to send mail to it: host, port and the inbox name as username with copy buttons, the password rule, then Laravel, Node and SMTP snippets. On wide screens the guide fills the reader area and the list keeps a short "No mail in X yet" note. On a phone the guide is the list step. In the narrow list pane it scored 6, note "show it in the message big area".
- The mark is C, a stack of mail with a flap, in the favicon, the sidebar brand and the README.
- Rejected:
  - B, an unread dot with message lines (6).
  - A, an M with an envelope flap (9, tied with C). Too close to Gmail's M.
