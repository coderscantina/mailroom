# Security policy

Mailroom is a local mail-testing server. The mail it captures is often a copy of what an app would send to real people, so it can hold real addresses, names, sign-in links and codes. We treat network exposure, access to captured mail, the rendering of captured HTML, outbound mail and release integrity as security-sensitive.

Releases use calendar versions, e.g. `v26.11.29-abc1234`.

## Supported versions

Security fixes are guaranteed for the latest release. Older releases do not receive backported patches.

| Release | Status        |
| ------- | ------------- |
| Latest  | Supported     |
| Older   | Not supported |

## Reporting a vulnerability

**Do not open a public GitHub issue for an unpatched vulnerability.**

Report suspected security issues through one of these channels, in order of preference:

1. **GitHub Security Advisories**, using private reporting:
   [Submit a security advisory](../../security/advisories/new)

2. **Email** to `security@coderscantina.com`
   Subject line: `mailroom security report`

Please include as much of the following as possible:

- Mailroom version, from `mailroom --version`
- Environment: OS, architecture, how you installed it, the bind addresses and whether an access token is set
- Affected component (SMTP, HTTP API, web UI, MCP, CLI, release to a relay, etc.)
- Reproduction steps or proof of concept, with a sample message if one triggers it
- Impact summary: what data or access is at risk and for whom
- Your estimated CVSS 3.1 score (optional, we may adjust)

You don't need to request a CVE. We handle that as part of the advisory process.

## Response expectations

- Acknowledgement within **72 hours**.
- Status update within **14 calendar days** if a fix is not yet available.
- We coordinate public disclosure after a fix or mitigation is ready.
- Credit is given to reporters in the advisory and release notes, with your consent.

## Disclosure policy

Once a fix is prepared:

1. A patch release is issued.
2. Release notes say that a security issue was addressed.
3. Detailed disclosure is delayed by 2 to 8 weeks depending on severity, so users can upgrade.
4. The GitHub Security Advisory and CVE (if applicable) are published after the waiting period.

Please contact us before any public disclosure.

## What we consider a security issue

- Reading or changing captured mail without the access token when one is set
- A browser tab reaching the API through DNS rebinding or a cross-origin request
- Script in a captured message running in the UI's origin, or a captured message escaping its sandbox
- Mail leaving Mailroom without an explicit release, or a release going somewhere other than the configured relay
- The access token or the relay password showing up in logs, API answers, `config.toml` or the database
- Path traversal or unsafe file handling in attachments, `ingest` or `export`
- A message or SMTP session that crashes the server or exhausts memory or disk past the configured limits
- Release integrity issues (tampered archives, a formula pointing at the wrong file, supply chain)

## What usually does not qualify

- Cosmetic UI defects
- Performance issues without a plausible security impact
- Anyone on the same machine reaching the default `127.0.0.1` listeners: Mailroom trusts local users by design
- Remote images in captured HTML loading when you choose to show them
- Misconfiguration that matches documented behavior, such as sharing your token
- Dependency version bumps, unless they introduce a new vulnerability surface in Mailroom

If you are unsure whether something qualifies, report it privately first. We would rather triage a non-issue than miss a real one.

## Other platforms

We do not monitor third-party vulnerability disclosure platforms. All reports must come through GitHub Security Advisories or `security@coderscantina.com`. Direct messages to maintainers on other channels are not a supported reporting path.
