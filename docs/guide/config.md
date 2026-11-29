# Configuration

Mailroom reads settings from flags, `MAILROOM_*` environment variables and `config.toml`. A flag wins over the environment, the environment over the file, and the file over the default. Secrets never come from the file.

`mailroom --help` and `mailroom <command> --help` print the same flags as this page. `--help` and `--version` work on every command.

## Commands

| Command | What it does |
| --- | --- |
| `mailroom serve` | Runs the SMTP listener, the HTTP server and the UI |
| `mailroom mcp` | Relays MCP between stdio and a running server |
| `mailroom sendmail` | Reads a message from stdin and stores it, like sendmail |
| `mailroom wait` | Waits for mail in an inbox and prints it, or just its code or link |
| `mailroom list` | Lists messages, newest first |
| `mailroom ingest` | Stores `.eml` files, folders of them and mbox files |
| `mailroom export` | Writes an inbox as an mbox file or a folder of `.eml` files |

The client commands (`mcp`, `sendmail`, `wait`, `list`, and `ingest` and `export` without `--data-dir`) talk to a running server over HTTP. They share two options:

| Flag | Variable | Default | Meaning |
| --- | --- | --- | --- |
| `--url <url>` | `MAILROOM_URL` | `http://127.0.0.1:8025` | The running server |
| `--token-file <path>` | `MAILROOM_TOKEN_FILE` | none | File with the access token, when the server needs one. `MAILROOM_TOKEN` holds the token itself |

## mailroom serve

| Flag | Variable | Default | Meaning |
| --- | --- | --- | --- |
| `--config <path>` | `MAILROOM_CONFIG` | `~/.config/mailroom/config.toml` | Settings file. A missing default file is fine, a missing file you name is an error |
| `--data-dir <path>` | `MAILROOM_DATA_DIR` | per user, see [data directory](#data-directory) | Where the database and the generated certificate live |
| `--smtp-bind <addr>` | `MAILROOM_SMTP_BIND` | `127.0.0.1:1025` | SMTP listener address |
| `--http-bind <addr>` | `MAILROOM_HTTP_BIND` | `127.0.0.1:8025` | HTTP server address, for the UI, the API and MCP |
| `--web-dir <path>` | `MAILROOM_WEB_DIR` | embedded build | Serve the web app from a folder, for UI work |
| `--max-message-size <size>` | `MAILROOM_MAX_MESSAGE_SIZE` | `25MB` | Largest message accepted. Bytes or a unit such as `512k`, `25MB`. Units are powers of 1,024 |
| `--max-recipients <n>` | `MAILROOM_MAX_RECIPIENTS` | `100` | Most recipients per message. Past it, RCPT answers SMTP 452 |
| `--disk-reserve <size>` | `MAILROOM_DISK_RESERVE` | `1GB` | Free disk to keep. Below it, ingest answers SMTP 452 |
| `--token-file <path>` | `MAILROOM_TOKEN_FILE` | none | File with the access token |
| (none) | `MAILROOM_TOKEN` | none | The access token itself, instead of a file |
| `--allow-host <name>` | `MAILROOM_ALLOW_HOST` | none | Host name a reverse proxy forwards, any port. Repeat the flag or separate names with commas. Needs a token, see [behind a reverse proxy](#behind-a-reverse-proxy) |
| `--smtp-auth-file <path>` | `MAILROOM_SMTP_AUTH_FILE` | none | SMTP logins, see [app setup](app-setup.md#logins-and-tls) |
| `--smtp-auth-allow-insecure` | `MAILROOM_SMTP_AUTH_ALLOW_INSECURE` | off | Accept PLAIN and LOGIN without TLS |
| `--smtp-tls <mode>` | `MAILROOM_SMTP_TLS` | `none` | `none`, `starttls` or `implicit` |
| `--smtp-tls-cert <path>` | `MAILROOM_SMTP_TLS_CERT` | generated | PEM certificate chain. Needs `--smtp-tls-key` |
| `--smtp-tls-key <path>` | `MAILROOM_SMTP_TLS_KEY` | generated | PEM private key |
| (none) | `MAILROOM_RELAY_PASSWORD` | none | The [relay](#relay) password |
| (none) | `MAILROOM_LOG` | `info,rmcp=warn` | Log filter, such as `debug` or `mailroom_server=debug`. See [logs](#logs) |

Boolean flags take no value: `--smtp-auth-allow-insecure`. For the variable, set it to `true`.

### Access token

Mailroom listens on `127.0.0.1` without a token. Any other bind address needs one, and so does `--allow-host`. Startup fails with a message when there is none, and when the token is shorter than 16 characters:

```sh
openssl rand -hex 24 > mailroom.token
mailroom serve --http-bind 0.0.0.0:8025 --token-file mailroom.token
```

With a token, the API and MCP need `Authorization: Bearer <token>`, and the UI asks for it once. `/healthz` stays open. The HTTP server also checks the `Host` and `Origin` headers, so a web page cannot reach it by DNS rebinding. Requests to the API and MCP that a browser marks `Sec-Fetch-Site: cross-site` are refused, so a page on another site cannot load mail through your browser. Scripts and agents send no such header. The UI itself can still be framed, for IDE preview panes.

### Network access

On a network bind, or behind `--allow-host`, the token, the session cookie and the mail travel as plain HTTP. Put a TLS proxy in front, and keep Mailroom itself bound to loopback when the proxy runs on the same machine.

#### Behind a reverse proxy

A proxy forwards the host name from the address bar. Name it with `--allow-host` so Mailroom accepts it in `Host` and `Origin`:

```sh
mailroom serve --allow-host mail.example.test --token-file mailroom.token
```

A minimal nginx server block, with certificates you already have:

```nginx
server {
    listen 443 ssl;
    server_name mail.example.test;
    ssl_certificate     /etc/ssl/mail.example.test.pem;
    ssl_certificate_key /etc/ssl/mail.example.test.key;

    location / {
        proxy_pass http://127.0.0.1:8025;
        proxy_set_header Host $host;
        proxy_http_version 1.1;
        proxy_buffering off;   # keeps the live event stream flowing
        proxy_read_timeout 1h;
    }
}
```

#### Open SMTP

SMTP is not covered by the HTTP token. When it binds beyond loopback without `--smtp-auth-file`, anyone who can reach the port can send mail into Mailroom, though they cannot read any. Startup logs one warning for that case. Set an auth file, see [app setup](app-setup.md#logins-and-tls), or keep SMTP on `127.0.0.1`.

## mailroom mcp

Takes `--url` and `--token-file`. See [MCP](mcp.md).

## mailroom sendmail

```text
mailroom sendmail [-t] [-i] [-f sender] [--inbox name] [--url url] [--token-file path] [recipient ...]
```

Reads a message from stdin. `-t` adds the To, Cc and Bcc addresses of the message to the recipients, `-i` (or `-oi`) keeps a line with a single dot from ending the message, and `-f` or `-r` sets the envelope sender (default: the From address). `--inbox` names the inbox, and an `X-Inbox` header in the message wins. Other `-o`, `-B` and `-F` options are accepted and ignored. The binary also acts as sendmail when it is called `sendmail` or `mailroom-sendmail`. It reads `MAILROOM_URL`, `MAILROOM_TOKEN_FILE` and `MAILROOM_TOKEN` like the other client commands.

## mailroom wait

```sh
mailroom wait --inbox shop --query 'to:ada@example.com' --extract code --timeout 20s
```

| Flag | Default | Meaning |
| --- | --- | --- |
| `--inbox <name>` | required | The inbox to watch. An unknown name waits for its first mail |
| `-q`, `--query <query>` | none | A [search](search.md) query |
| `--since <value>` | `now` | `now`, a duration like `2m`, `0` for everything, a message id or an RFC 3339 time |
| `--count <n>` | `1` | How many matching messages to wait for, 1 to 100 |
| `--timeout <time>` | `10s` | `500ms`, `10s`, `2m`, at most `120s` |
| `--extract <what>` | none | `code` or `link`: wait for mail with one, and print only that |
| `--json` | off | Print the API's JSON |

Exit code 0 means a match, 124 a timeout and 1 any other error. More in the [testing guide](testing.md#the-command-line).

## mailroom list

| Flag | Default | Meaning |
| --- | --- | --- |
| `--inbox <name>` | all | Only this inbox |
| `-q`, `--query <query>` | none | A [search](search.md) query |
| `--limit <n>` | `20` | How many messages, 1 to 500 |
| `--json` | off | Print the API's JSON |

## mailroom ingest

```sh
mailroom ingest --inbox shop mails/ archive.mbox
```

Takes one or more paths: `.eml` files, folders of them and mbox files, stored in the order given. `--inbox <name>` sets the inbox unless a message has an `X-Inbox` header. `--data-dir <path>` writes into a data directory directly, without a server. Stop a server that uses that directory first.

## mailroom export

```sh
mailroom export --inbox shop --mbox shop.mbox
mailroom export --inbox shop --dir shop-eml/
```

`--inbox <name>` is required, plus one of `--mbox <file>` (one mbox file) or `--dir <folder>` (one `<id>.eml` per message). Messages come oldest first. `--data-dir <path>` reads a data directory directly, without a server.

## config.toml

The file has the same names as the flags, with `_` for `-`:

```toml
# ~/.config/mailroom/config.toml
data_dir = "/var/lib/mailroom"
smtp_bind = "127.0.0.1:1025"
http_bind = "127.0.0.1:8025"
max_message_size = "25MB"
max_recipients = 100
disk_reserve = "1GB"
token_file = "/etc/mailroom/token"
allow_host = ["mail.example.test"]
smtp_auth_file = "/etc/mailroom/smtp-users"
smtp_auth_allow_insecure = false
smtp_tls = "starttls"
smtp_tls_cert = "/etc/mailroom/cert.pem"
smtp_tls_key = "/etc/mailroom/key.pem"
web_dir = "apps/web/dist"
```

Sizes are a number of bytes or text with a unit. An unknown key is an error, so a typo does not go unnoticed. A key that names a token, a password or a secret is an error too, unless it ends in `_file`. The path is always `~/.config/mailroom/config.toml`, also on Windows (`C:\Users\<you>\.config\mailroom\config.toml`).

## Relay

Release sends a stored message on to a real mailbox. It is off until `config.toml` has a `[relay]` table. There is one relay per instance:

```toml
[relay]
host = "smtp.example.test"
port = 587                       # default: 25 with tls "none", 587 with "starttls", 465 with "implicit"
tls = "starttls"                 # "none", "starttls" (default) or "implicit"
auth = "plain"                   # "plain" (default) or "login", used with a username
username = "qa"
password_file = "/run/secrets/relay-password"
allowed_recipients = ["*@example.test"]
from = "qa@example.test"         # used when the release names no From
subject_prefix = "[Mailroom] "   # added when the release names none
```

- The password comes from `password_file` or the `MAILROOM_RELAY_PASSWORD` variable. `password` in the file is an error.
- `allowed_recipients` is the list of patterns every release recipient must match. `*` stands for any run of characters. **An empty list, or none, blocks every release.** `["*"]` allows any recipient.
- A release with no relay answers 409 `relay_not_configured`. A recipient outside the list answers 422 `release_blocked`.
- Mail leaves your machine only through a release. Mailroom makes no other outbound requests unless you ask for a link check.

## Data directory

The default is the per-user data directory:

| OS | Default |
| --- | --- |
| macOS | `~/Library/Application Support/mailroom` |
| Linux | `$XDG_DATA_HOME/mailroom`, usually `~/.local/share/mailroom` |
| Windows | `%APPDATA%\mailroom` |

It holds the SQLite database and, with `--smtp-tls` and no certificate of your own, `tls/smtp-cert.pem`. To start over, stop the server and delete the folder. Use `--data-dir` for a throwaway instance in tests or CI.

A data dir that Mailroom creates is private to your user (mode 0700 on Unix). One that exists keeps its mode, so check it on a shared machine.

## Logs

The default filter is `info,rmcp=warn`. At DEBUG and TRACE the logs can contain mail text, codes and links, MCP tool calls and their results among them, so keep those levels for local work and do not ship them to a shared log service. A `MAILROOM_LOG` value replaces the default.

## Retention

Each inbox keeps at most 1,000 messages and 7 days of mail by default. When a cap is passed, the oldest messages go first, after each stored message and every minute. Deleting is permanent. Change or switch off either cap per inbox in the UI under the inbox menu, "Inbox settings", or over the API:

```sh
curl -s -X PATCH http://127.0.0.1:8025/api/inboxes/shop -H 'Content-Type: application/json' \
  -d '{ "max_messages": 200, "max_age_hours": 24 }'
```

`null` switches a cap off. Retention is not a server setting, so no flag or file key sets it.
