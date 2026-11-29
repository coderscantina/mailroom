# Repository metadata

The GitHub settings for `coderscantina/mailroom`. GitHub keeps them outside the repo, so this file is the source to apply them from once the repo exists.

## Description

Local mail testing for developers and coding agents. Captures SMTP mail into project inboxes, with a web UI, wait and assert API, link and code extraction and an MCP server. One Rust binary.

## Topics

`email-testing`, `smtp`, `smtp-server`, `mail-testing`, `developer-tools`, `mcp`, `testing`, `rust`, `mailpit-alternative`

## Apply

```bash
gh repo edit coderscantina/mailroom \
  --description "Local mail testing for developers and coding agents. Captures SMTP mail into project inboxes, with a web UI, wait and assert API, link and code extraction and an MCP server. One Rust binary." \
  --add-topic email-testing,smtp,smtp-server,mail-testing,developer-tools,mcp,testing,rust,mailpit-alternative \
  --enable-discussions
```

## Secrets

The release workflow reads the Coder's Cantina org secrets for signing and notarization (`MACOS_CERTIFICATE`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGN_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD`), and `HOMEBREW_TAP_TOKEN` to commit the formula to `coderscantina/homebrew-tap`. Grant the repo access to them before the first tag.
