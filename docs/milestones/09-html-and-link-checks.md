# Milestone 09: HTML and link checks

## Outcome

The Checks tab shows how well a message's HTML is supported across mail clients, based on caniemail, and which of its links are broken.

## Dependencies and ownership

Requires 04. Mail owns the checks in `crates/mail`. Frontend owns the Checks tab.

## Work

1. Embed the pinned caniemail data from 01, compacted at build time to what the check needs.
2. Build the HTML check: find the CSS properties, HTML elements and attributes in the message, look up support per client family, and compute a score with the failing features grouped by client. Compute it on request and cache it per message.
3. Build the link check: HEAD with GET fallback, per-domain concurrency limits, a timeout, redirects followed and shown, and results cached per message. It runs only when the user starts it.
4. Build the Checks tab per [design.md](../design.md#healthy-is-quiet): a score and failing features, and link results with status codes.

## Acceptance criteria

- The HTML check report for each fixture matches a stored expected report.
- The link check against a local test server reports 200, 301 to 200, 404, timeout and DNS failure correctly.
- No request leaves the machine on ingest or when the tab opens. A test asserts it.

## Evidence and handoff

The report goes to `docs/evidence/m09-html-and-link-checks.md`, with screenshots in `docs/evidence/m09/`.
