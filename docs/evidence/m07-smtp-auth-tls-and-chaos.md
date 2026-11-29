# Milestone 07: SMTP auth, TLS and chaos

Built on 2026-11-29 on branch `task/w4-m07`, from `1931cee`. Screenshots are in [m07/](m07/). Machine: Apple M1 Pro, macOS 27.2.1, Rust 1.100.0, Bun 1.4.5.

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| `lettre` and `swaks` sessions pass with each AUTH method, over STARTTLS and implicit TLS, and are refused with bad credentials when an auth file is set | `apps/server/tests/smtp_session.rs` "each_auth_method_passes_over_starttls_and_implicit_tls_and_bad_credentials_are_refused": lettre 0.11.24 sends with PLAIN and LOGIN, a raw TLS socket with CRAM-MD5 (lettre has no CRAM-MD5), each over both TLS modes, each with a right and a wrong password. The mail lands in the inbox the auth file entry names, wrong passwords get 535, and a session without a login gets 530. `swaks` is not installed on this machine, so the third-party client is Python 3.15 `smtplib`, run by hand against the binary: see [Python smtplib](#python-smtplib). |
| With chaos RCPT 451 at 100%, every send to that inbox fails with 451, and other inboxes are unaffected | `apps/server/tests/smtp_session.rs` "chaos_set_over_the_api_fails_the_next_session_of_that_inbox_only": after `PATCH /api/inboxes/flaky`, five lettre sends as `flaky` fail with 451 while five as `calm` are stored. The e2e journey "chaos switched on in the settings fails the next SMTP session of that inbox only" does the same from the UI and reads `451 4.0.0 Chaos: ...` off a raw session. |
| Settings changes apply to the next session without a restart | Both tests above change the setting on a running server and open a new SMTP session right after. Switching chaos off again lets the next send through. "retention caps and plus-address tags are checked, saved and read back" lowers a cap in the UI and sees the sidebar count drop at once. |

## What was built

- **Auth file** (`crates/smtp/src/auth.rs`): `username:hash` or `username:hash:inbox` per line. The hash is bcrypt as `htpasswd -nB` writes it, or `{PLAIN}password`. With a file, MAIL FROM needs a login (530), wrong credentials are 535, and PLAIN and LOGIN answer 538 outside TLS unless `--smtp-auth-allow-insecure` is set. bcrypt runs on the blocking pool.
- **CRAM-MD5**: without an auth file it takes any credentials, like PLAIN and LOGIN. With one it works for `{PLAIN}` entries only, because the server has to sign the challenge with the password. EHLO lists only the mechanisms that can work on the connection as it is.
- **STARTTLS and implicit TLS** (`crates/smtp/src/tls.rs`, `connection.rs`): rustls 0.23 with ring. `--smtp-tls none|starttls|implicit`, default `none`. The certificate comes from `--smtp-tls-cert` and `--smtp-tls-key`, else a self-signed one (rcgen 0.14) is made in `<data dir>/tls` on first use and read from there afterwards, its key with mode 0600. STARTTLS drops what the client sent ahead of the handshake and starts the session over (RFC 3207).
- **Chaos** (`crates/smtp/src/chaos.rs`): the session asks its handler for the inbox's triggers at every MAIL FROM, RCPT TO and AUTH, and shared dice decide. In a `dev-clock` build the dice are seeded, so a trigger below 100% fails the same sends on every run.
- **Inbox settings** (`crates/api/src/inbox.rs`, `crates/store/src/settings.rs`, `apps/server/src/http/inboxes.rs`): `GET` and `PATCH /api/inboxes/{inbox}` with `Inbox`, `InboxSettings` and `InboxPatch`. Migration `0004_chaos.sql` adds one nullable `chaos` column. The writer keeps the triggers of inboxes with chaos on in memory, so SMTP reads them without a query. `InboxSummary.chaos` and `Info.smtp.auth` and `.tls` are real now.
- **Settings view** (`apps/web/src/views/InboxSettingsView.vue`, `components/settings/`): `/inboxes/<name>/settings`, reached from the list's inbox menu and the command palette. One form with Retention, Tags and Chaos, saved as a whole. The sidebar's chaos marker follows a save at once.
- **Guide**: [docs/guide/testing.md](../guide/testing.md) has "Test your real SMTP settings" and "Make sends fail on purpose".

## The stalled sender from milestone 05

The SMTP session was not at fault. The code extractor was.

- **What happened**: `candidate` in `crates/mail/src/extract.rs` counted each run of letters or digits to its end, from every position of a line. A 50 KB line without spaces cost about 1.25 billion character checks. Found by sampling the server while a test sent such messages: all CPU time was in `mailroom_mail::extract::candidate`.
- **Measured** (`cargo test --release`, one 50 KB one-line body, `Mail::parse(..).ingest(..)`):

| Body | Before | After |
| --- | --- | --- |
| 50 KB of lowercase letters, one line | 1.43 s | 1.9 ms |
| 50 KB of `x`, one line | 0.97 s | 7.3 ms |
| 50 KB of words | 1.3 ms | 2.1 ms |

- **Why "about the 58th"**: at about a second per message, 58 messages is about a minute. That fits a sender that gives up after 60 s, and a Python sender whose body had spaces or line breaks would not have hit it. The Bun script is gone, so this part is an inference, not a measurement.
- **Fix**: no code is longer than 10 characters, so the count stops there. The corpus tests (precision and recall 1.00) are unchanged.
- **The session itself**: `apps/server/tests/smtp_session.rs` "long_one_line_messages_arrive_complete_pipelined_and_one_at_a_time" sends 60 messages with a 50 KB one-line body in one 3 MB write that nobody but the server reads, then 60 more one per reply, and reads all 120 back byte for byte. Both ways took the same time per message. Before the fix, a run of this test with 120 messages per mode did not finish in five minutes.
- Extraction runs on the SMTP session's task for messages up to 256 KB, so each slow message also held a runtime thread.

## Python smtplib

`swaks` is not installed. This ran against `target/debug/mailroom serve --smtp-auth-file <file> --smtp-tls <mode>` on 127.0.0.1:1311 and :1312. The auth file came from `htpasswd -nbB shop s3cret` with `:storefront` appended, plus `ci:{PLAIN}pipeline`. The client trusted the generated `tls/smtp-cert.pem` as its CA, with full certificate checks.

```text
starttls  PLAIN     right password: 250 sent
starttls  PLAIN     wrong password: 535 5.7.8 Authentication credentials invalid
starttls  LOGIN     right password: 250 sent
starttls  LOGIN     wrong password: 535 5.7.8 Authentication credentials invalid
starttls  CRAM-MD5  right password: 250 sent
starttls  CRAM-MD5  wrong password: 535 5.7.8 Authentication credentials invalid
implicit  PLAIN     right password: 250 sent
implicit  PLAIN     wrong password: 535 5.7.8 Authentication credentials invalid
implicit  LOGIN     right password: 250 sent
implicit  LOGIN     wrong password: 535 5.7.8 Authentication credentials invalid
implicit  CRAM-MD5  right password: 250 sent
implicit  CRAM-MD5  wrong password: 535 5.7.8 Authentication credentials invalid
```

Afterwards each server held 2 messages in `storefront` and 1 in `ci`, `/api/info` said `{ "auth": true, "tls": "starttls" }` (and `implicit`), and neither the server logs nor `/api/info` held a password, a hash or key material (`grep -c` gave 0).

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass, also with `--features dev-clock` on the server |
| `cargo test --workspace` | 139 passed. New: `crates/smtp` auth (3), chaos (1) and session tests (4), `crates/api` inbox (2), `crates/store/tests/settings.rs` (1), server config (1), `apps/server/tests/smtp_session.rs` (5) |
| `cargo test -p mailroom-server --features dev-clock` | 56 passed, with "a_chaos_probability_fails_the_same_sends_on_every_run" |
| `export-types -- --check` | pass, 55 files |
| `bun run typecheck`, `lint`, `test` | pass, 15 tests (new: `components/settings/form.test.ts`, 2) |
| `bun run build && bun run e2e` | 39 passed with `MAILROOM_E2E_PORT_OFFSET=300` (new: `e2e/settings.spec.ts`, 3) |
| axe and horizontal overflow on the settings view | no violations and no overflow in dark and light at 1440, 1024, 768 and 390, also with errors showing |

## Screenshots

The settings of an inbox with chaos on, dark and light at each width: `settings-chaos-{dark,light}-{1440,1024,768,390}.png`. Also at 1440 and 390 in both themes: `settings-*` (chaos off), `settings-errors-*` (a cap of 0 and a code of 250) and `settings-menu-*` (the entry in the inbox menu). `settings-chaos-de-*-390.png` is German at phone width, the longest labels.

![Settings with chaos on, dark at 1440](m07/settings-chaos-dark-1440.png)

## Changes to shared files

- `Cargo.toml`: `bcrypt` 0.19, `hmac` 0.13 and `md-5` 0.11 as workspace dependencies. `hmac` and `md-5` were already in the lock file through sqlx.
- `crates/api`: a new module `inbox.rs`, two roots in `export.rs`, and the generated `Inbox`, `InboxSettings`, `InboxPatch`, `ChaosSettings` and `ChaosTrigger`.
- `crates/store`: `migrations/0004_chaos.sql`, a new `settings.rs`, the inbox read in `query.rs` (the list now reads the chaos flag), one job variant and one field in `writer.rs`, one line in `mutate.rs` so deleting an inbox ends its chaos.
- `crates/mail/src/extract.rs`: the run cap described above. This file belongs to mail processing, not to this milestone's list. Mike's brief asked for the fix if the server was at fault.
- `apps/server/src/state.rs`: the `smtp` field. `http/mod.rs`: the inbox routes share one `routes!` call with the delete. `http/api.rs`: the real `smtp.auth` and `smtp.tls`.
- `apps/web`: `settings.*` in both locale catalogs, `inbox` in the query keys, two client methods, the route, one menu item, one palette action, `data-demo="chaos-marker"` on the sidebar marker, and a login option and early return on refusal in `e2e/smtp.ts`.
- `docs/contracts/mail-model.md`, `docs/contracts/api.md`, `docs/technical-briefing.md`: the auth file format, the chaos rules that were open, the patch ranges, and TLS being off by default.

## Deviations and open points

- **`{PLAIN}` entries in the auth file.** The brief asks for bcrypt and for CRAM-MD5, and the criterion wants bad CRAM-MD5 credentials refused. A hash cannot verify CRAM-MD5, so an entry may hold its password as `{PLAIN}password`. The file is still only named by a path and never logged or returned. If plain-text passwords in that file are not wanted, the alternative is CRAM-MD5 without an auth file only. Mike's call.
- **TLS is off by default.** The briefing says the certificate is "made on first start". It is made on the first start with `--smtp-tls starttls` or `implicit`. Offering STARTTLS by default would break clients that upgrade when they can and then reject the self-signed certificate.
- **`InboxSettings` has no `rules` yet.** Milestone 08 owns rules and adds the key to `InboxSettings`, `InboxPatch`, the store patch and the form.
- **A lower cap deletes at once.** The patch runs a retention pass before it answers, so the UI never shows a cap that the inbox is over.
- **Commit trailer.** The commits say `Co-Authored-By: Claude Fable 5.2`, the model that wrote them, not the Opus line of the brief.
- The auth file is read at startup. A change to it needs a restart.

## Not verified

- `swaks` itself, see above.
- A real mail framework (Laravel, nodemailer) against the self-signed certificate. lettre and Python `smtplib` both verified it as a trusted CA.
- WebKit and Firefox for the settings view. The journeys run in Chromium, as before.
- The release binary size with rustls server code, bcrypt and rcgen linked in. Milestone 10 measures the binary.

## Follow-ups

- `--destructive` on the light canvas is 4.3:1, under AA. The settings form uses `destructive-foreground` in light. `TokenPrompt.vue` still uses `text-destructive`.
- `dropped` and `confidence` in `extract.rs` scan every word of the source for each candidate. A long line with thousands of code-like tokens would be quadratic there too. Not measured as a problem.
- A login with an unknown username returns faster than one with a known username and a bcrypt hash. Fine for a local tool, worth knowing.
- The settings view shows an empty state for an unknown inbox, although `PATCH` would create it. Pre-configuring an inbox before its first mail works over the API only.
