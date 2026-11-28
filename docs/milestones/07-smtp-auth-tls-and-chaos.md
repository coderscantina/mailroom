# Milestone 07: SMTP auth, TLS and chaos

## Outcome

Apps can test their production mail config against Mailroom: real AUTH, STARTTLS or implicit TLS. Per-inbox chaos injects SMTP errors so retry handling gets exercised. Inbox settings are edited in the UI.

## Dependencies and ownership

Requires 02, and 04 for the settings UI. Mail owns `crates/smtp`. Frontend owns the inbox settings view. Integration owns `PATCH /api/inboxes/{inbox}` and config.

## Work

1. Add an auth file (htpasswd-style, bcrypt), entries that map to an inbox, CRAM-MD5, and the TLS-required rule for PLAIN and LOGIN with `--smtp-auth-allow-insecure`.
2. Add STARTTLS and implicit TLS with rustls. A cert and key come from flags, otherwise a self-signed certificate is generated into the data dir on first use.
3. Add chaos per [mail model](../contracts/mail-model.md#chaos), with a seeded RNG under `dev-clock` for tests.
4. Add an inbox settings view: retention caps, plus-address tags, and chaos triggers. The sidebar marks an inbox with chaos on.

## Acceptance criteria

- `lettre` and `swaks` sessions pass with each AUTH method, over STARTTLS and implicit TLS, and are refused with bad credentials when an auth file is set.
- With chaos RCPT 451 at 100%, every send to that inbox fails with 451, and other inboxes are unaffected.
- Settings changes apply to the next session without a restart.

## Evidence and handoff

The report goes to `docs/evidence/m07-smtp-auth-tls-and-chaos.md`, with settings screenshots in `docs/evidence/m07/`.
