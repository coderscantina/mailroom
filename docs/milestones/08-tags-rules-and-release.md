# Milestone 08: Tags, rules and release

## Outcome

Mail is tagged automatically from plus-addresses, headers and per-inbox rules, and by hand. A captured message can be released to a real SMTP relay to see it in a real client.

## Dependencies and ownership

Requires 04. Mail owns tagging and release in `crates/mail`. Frontend owns the tag editor, the rules editor and the release dialog. Integration owns the relay config and endpoints.

## Work

1. Add tagging per [mail model](../contracts/mail-model.md#tags): plus-address, `X-Tags`, rules evaluated with the shared search parser, and manual edits with `t`.
2. Add tags in the sidebar under inboxes, with counts and live updates, and `tag:` in search.
3. Add the relay config in `config.toml` with the password from env or a file. Add `POST /api/messages/{id}/release` with the recipient allowlist, From override and subject prefix, and the release record on the message.
4. Add a release dialog that defaults to the envelope recipients, shows the allowlist result before sending, and reports the relay's answer.

## Acceptance criteria

- The fixture expectations for tags pass, and a rule added in the UI tags the next matching message.
- A release to a local test SMTP server delivers the raw message byte for byte, apart from any configured From or subject change.
- A recipient outside the allowlist is refused before connecting to the relay.
- The relay password never appears in logs, the API or SQLite. A test greps all three.

## Evidence and handoff

The report goes to `docs/evidence/m08-tags-rules-and-release.md`, with screenshots in `docs/evidence/m08/`.
