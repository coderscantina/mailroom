# Milestone 09: HTML and link checks

Built on 2026-11-29 on branch `task/w4-m09`, from `1931cee` (main). caniemail is the pinned commit `cb8109c3` (2026-09-16). Screenshots are in [m09/](m09/). Machine: Apple M1 Pro, 10 cores, 32 GB, macOS 27.2, Rust 1.100.0, Bun 1.4.5.

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| The HTML check report for each fixture matches a stored expected report | `crates/mail/tests/html_check.rs` checks the 26 fixtures with an HTML body against `crates/mail/tests/html-check/<fixture>.json` and asserts that the other 24 have no report. The reports were written once with `MAILROOM_BLESS=1` and reviewed: see [corpus scores](#corpus-scores) and the two read by hand below. |
| The link check against a local test server reports 200, 301 to 200, 404, timeout and DNS failure correctly | `crates/mail/tests/link_check.rs` "reports_ok_redirect_not_found_timeout_and_dns_failure": a local server answers `/ok` 200, `/moved` 301 to `/ok`, `/missing` 404 and `/slow` after 2 s with a 500 ms link limit; a test resolver fails `nowhere.invalid`. The results are 200, 200 with `final_url` and one `{ status: 301 }` redirect, 404, `timeout` after at least 500 ms, and `dns`. Three more tests cover the GET fallback, the 5-redirect stop and at most 2 requests to one host at a time. By hand on the debug server, the same five cases from the UI: [checks-links-dark-1440.png](m09/checks-links-dark-1440.png). |
| No request leaves the machine on ingest or when the tab opens. A test asserts it | `apps/server/tests/checks.rs` "no_request_leaves_until_the_link_check_runs": the message's links, image, stylesheet and `List-Unsubscribe` point at a local server that counts connections. Ingest, then `GET` of the detail, `/html`, `/html?remote=1`, `/links`, `/codes`, `/html-check` and `/link-check`: 0 connections. Then `POST /link-check`: 3 connections, one per distinct link. The e2e journey "the Checks tab shows the HTML check and runs the link check only on request" does the same through the UI: opening the message and the Checks tab sends nothing, clicking "Check links" sends HEAD to `/ok`, HEAD and GET to `/missing`. |

## What was built

- **caniemail data** (`crates/mail/data/caniemail.tsv`, 28 KB): `cargo run -p mailroom-mail --bin compact-caniemail -- .sources/caniemail` reads the pinned checkout's `_features/*.md` and `_data/nicenames.yml` and keeps, per feature, its slug, title and the support code of the latest test per client and platform (`y`, `a`, `n`, `u`, or `-` when not tested). 308 features, 48 client and platform columns. caniemail's MIT notice heads the file, so it ships inside the binary with the data. The front matter is a YAML flow map with tabs and trailing commas that a strict YAML parser refuses (Bun's rejected 167 of 308 files), so the bin reads that one shape itself.
- **HTML check** (`crates/mail/src/check/html.rs`): a small tokenizer finds elements, attributes, `<style>` and `style=""` CSS (properties, values, functions, units, at-rules, media features, selectors and combinators, `!important`, custom properties, nesting) and image formats from `src`, `srcset` and `url()`. Comments count as `html-comments` and their content is skipped, so Outlook conditional markup does not count. Each feature found looks up the latest support per client. The score is the share of supported feature and client pairs over every tested client, partial support counting half. An issue is a feature some clients lack (`error`) or support in part (`warning`), with the clients and the first line that uses it. Per client: its score and the features it lacks or supports in part. The check passes at 75 or more.
- **Link check** (`crates/mail/src/check/links.rs`): reqwest 0.13 with HTTP/1 and rustls on the ring provider plus the platform verifier. HEAD first, GET when HEAD answers 400 or more or is not valid HTTP; the GET body is never read. Redirects are followed by hand so each one is reported. Limits from the contract: 200 distinct http and https links, 8 at a time, 2 per host, 5 s per link, 5 redirects, 30 s in total. Errors are codes: `timeout`, `dns`, `connect`, `tls`, `too_many_redirects`, `invalid_url`, `protocol`. Proxies from the environment are not used, so a link to `localhost` reaches the developer's app.
- **Cache** (`crates/store/migrations/0006_checks.sql`, `crates/store/src/checks.rs`): one `message_checks` row per message. The HTML check is computed on the first request and kept with the caniemail revision and a rules version; a row with another version is computed again. The link check stores the last run and its time. The writer saves both, and `purge` deletes the row with the message. Upgrade: existing mail has no row, so its HTML check runs on the first request and its link check reads as never run.
- **Endpoints** (`apps/server/src/http/checks.rs`): `GET /api/messages/{id}/html-check` (404 without HTML), `GET /api/messages/{id}/link-check` (the last result, no request), `POST /api/messages/{id}/link-check` (runs it, stores it, sends `message.link_checked`). All take `latest` with `?inbox=`.
- **Checks tab** (`apps/web/src/components/mail/ChecksTab.vue`): the HTML score with a check mark when it passes or a warning in warning ink when it fails, the features found, and the issues by feature (title linking to caniemail.com, line, the first three clients and "and N more") or by client (score and the features it lacks). When the check passes, error icons stay muted: color only where the check failed. Below it the links: a "Check links" button with the privacy note before the first run, then a summary ("5 checked, 3 broken"), the time, and per link the status chain (`301 → 200`) or the error, the URL, where it ends and the time. In a narrow pane the status stacks above the URL. The tab is enabled when the message has HTML or links.
- **Reader header** (`ReaderFacts.vue`, `facts.ts`): the check status at the end of the facts row: "Checks pass" in muted text, or "HTML 74", "HTML 74, 3 broken" or "3 broken" in warning ink. It reads the HTML check and the last link check, never runs one.

## Corpus scores

| Score | Fixtures |
| --- | --- |
| 100 | 8 fixtures with one or two supported features, such as the Rails and Symfony mails |
| 95, 96 | `nodemailer-magic-link-de`, `nodemailer-otp` |
| 82 to 86 | 15 fixtures, among them both Laravel mails (83) and the receipts (86) |
| 75 | `charset-windows-1252`: a bare `<html><body><p>`. `<body>` is unsupported in 14 clients and partial in 13 |

Read by hand:

- `rails-magic-link`: the HTML is four `<p>` and one `<a>` without `target`. The report has one feature, `html-p`, supported everywhere, score 100.
- `nodemailer-otp`: `<div>`, `<p>`, and inline `max-width:480px`, `font-size:32px`, `letter-spacing:8px`, `font-weight:bold` and `color:#666`. The report has 7 features (`html-div`, `html-p`, `css-max-width`, `css-font-size`, `css-letter-spacing`, `css-font-weight`, `css-unit-px`; `#666` is not taken for a unit, `font-family` and `color` have no caniemail page) and four partial-support warnings on lines 1 and 3, score 96.

The pass line of 75 was set on these numbers: a bare `<body><p>` scores 75, Laravel's template 83, and the demo "Your winter lookbook" built on flexbox, grid, `linear-gradient()`, `@media (prefers-color-scheme)` and `<video>` scores 74.

## Binary size

Release builds (`cargo build --release -p mailroom-server --bin mailroom`, fat LTO, stripped), each in its own target dir, both embedding the same web build:

| Build | Bytes |
| --- | --- |
| `main` at `1931cee` | 10,966,528 (10.5 MiB) |
| this branch | 12,955,152 (12.4 MiB) |
| added | 1,988,624 (1.9 MiB) |

The caniemail table is 28 KB of that. The rest is the HTTP client: reqwest, hyper's client side, rustls with ring and the platform verifier. Milestone 07 brings rustls and ring for SMTP TLS, so after both merge part of this is shared. 12.6 MiB of headroom stays under the 25 MB target. `strings` finds caniemail's copyright line in the binary.

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | 136 passed. New: `crates/mail/tests/html_check.rs` (1), `crates/mail/tests/link_check.rs` (4), unit tests in `check/caniemail.rs` (1) and `check/html.rs` (3), `crates/store/tests/checks.rs` (2), `apps/server/tests/checks.rs` (3) |
| `export-types -- --check` | pass |
| `bun run typecheck`, `lint`, `test` | pass, 18 tests (new: `facts.test.ts` 3, `checks.test.ts` 2) |
| `bun run build && bun run e2e` | 37 passed, with `MAILROOM_E2E_PORT_OFFSET=500` (new: "the Checks tab shows the HTML check and runs the link check only on request") |

Screenshots: the demo data from `scripts/demo-seed.ts` plus one scratch HTML mail whose links point at a scratch Bun server on 127.0.0.1:8551 (`/lookbook` 200, `/moved` 301, `/missing` 404, `/slow` after 8 s) and one `.invalid` host. Dark and light at 1440, 1024, 768 and 390: the HTML issues (`checks-*`), the link results (`checks-links-*`), the issues by client (`checks-by-client-*-1440`) and a passing message with "Checks pass" (`checks-pass-*-1440`). axe finds no violation in the tab (e2e journey).

## Changes to shared files

- `crates/api`: a new `check` module with `HtmlCheck`, `HtmlIssue`, `ClientScore`, `Severity`, `LinkCheck`, `LinkCheckList`, `LinkError` and `Redirect`, and the two export roots. Generated files and `openapi.json` regenerated.
- `docs/contracts/api.md`: the `GET /api/messages/{id}/link-check` row, `LinkCheckList`, and the fields milestone 09 adds to `HtmlCheck` (`pass`, `features`, `clients`) and `LinkCheck` (`redirects`, the error codes).
- `apps/server/src/hub.rs`: the `MessageLinkChecked` event. `state.rs`: the `LinkChecker`. `http/mod.rs`: the three routes. `http/messages.rs`: `resolve` is `pub(super)` so the check handlers share it.
- `crates/store/src/writer.rs`: the `SaveCheck` job and the `message_checks` delete in `purge`.
- `Cargo.toml`: `reqwest` 0.13.5 (no default features, `rustls-no-provider`) and `rustls-platform-verifier` 0.7.
- `apps/web/src/i18n/{en,de}.json`: a `checks` group and `reader.checkBroken`.

## Deviations and open points

- **One-time links**: the link check requests every link, and frameworks such as Laravel and Rails answer HEAD with their GET handler. Checking a verify, reset or magic link can use it up. The tab says so before the first run. Skipping the primary link, or links of those kinds, would avoid it but changes what the check covers, so it is left to Mike.
- **Pass line**: 75 is a heuristic over equal-weighted clients, and caniemail weighs a webmail that drops `<body>` the same as Gmail. A score per market share would need data caniemail does not have.
- **`GET /link-check`** is new: the contract only had the POST, and the tab needs the stored result without running the check.
- **`LinkCheck.error`** is a code, not free text, so the UI can translate it.
- **Issues**: a feature some clients lack and others support in part gives two issues, one per severity, instead of one with mixed clients.
- **Migration order**: `0006` lands before 07's `0004` and 08's `0005`. A data dir that ran 0006 before those exist needs sqlx to apply the lower versions afterwards; check this when the branches merge.
- **Third-party notices**: the caniemail notice ships inside the embedded table. A visible notices file is for milestone 10.

## Not verified

- HTTPS has no automated test: every test uses plain HTTP on 127.0.0.1. By hand on the debug server, `https://example.com/` answered 200 in 24 ms and `https://expired.badssl.com/` gave `tls` (it gave `connect` until the classifier looked inside the connector's nested I/O errors).
- The 30 s total limit and the 200-link limit have no test; the limits are plain parameters of `LinkLimits`.
- Windows and Linux: the platform verifier and the system resolver were only run on macOS.
