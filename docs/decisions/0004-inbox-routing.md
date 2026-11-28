# 0004: The SMTP username picks the inbox

Status: Adopted by Mike on 2026-11-28.

## Problem

Several apps on one machine send to the same Mailroom. Mailpit has one inbox per instance, and its maintainer turned down multi-inbox requests. Mailroom has to separate mail per project without code changes in the apps.

## Constraints

- Every mail framework already has an SMTP username setting.
- New projects must not need setup before their first mail.
- Tests and agents address an inbox by name.

## Choice

- An `X-Inbox` header wins. Next comes the SMTP AUTH username, and with neither the mail goes to `default`.
- An unknown name creates the inbox on first use, with the default settings.
- Without an auth file, any password is accepted. With one, entries map credentials to an inbox.
- The details are in the [mail model](../contracts/mail-model.md#inbox-routing).

## Rejected alternatives

- One SMTP port per inbox: ports have to be managed, and every new project needs config on both sides.
- Recipient rules: these need setup before the first mail, and apps that send to real customer addresses would scatter across inboxes.

## Consequences

- Apps that send without AUTH land in `default` until they set a username. The docs show the setting for Laravel, Symfony, Rails, Django and Node mailers.
- Chaos on MAIL FROM and RCPT TO keys off the AUTH username, because `X-Inbox` arrives only with DATA.

## Affected contracts

[Mail model](../contracts/mail-model.md), [API contract](../contracts/api.md), milestones [02](../milestones/02-workspace-storage-and-ingest.md) and [07](../milestones/07-smtp-auth-tls-and-chaos.md).
