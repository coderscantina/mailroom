# Set up your app

Every app sends its mail to the same place:

| Setting | Value |
| --- | --- |
| Host | `127.0.0.1` |
| Port | `1025` |
| Username | the inbox name, for example `shop` |
| Password | anything, unless Mailroom runs with an [auth file](#logins-and-tls) |
| Encryption | none, unless Mailroom runs with `--smtp-tls` |

## The username is the inbox

Mailroom sorts mail by the SMTP username. `shop` and `auth` are two inboxes, so several apps and test runs share one instance without seeing each other's mail. An inbox is created by its first mail.

- A mail with an `X-Inbox: shop` header goes to `shop`, whatever the username says.
- Without a username or a header, the mail goes to `default`.
- Names are lowercased, and any character outside `a-z 0-9 - _ .` becomes `-`. `Shop Frontend` is `shop-frontend`.

## Laravel

```dotenv
MAIL_MAILER=smtp
MAIL_HOST=127.0.0.1
MAIL_PORT=1025
MAIL_USERNAME=shop
MAIL_PASSWORD=secret
MAIL_ENCRYPTION=null
```

## Symfony

```dotenv
# .env.local
MAILER_DSN=smtp://shop:secret@127.0.0.1:1025
```

## Rails

```ruby
# config/environments/development.rb
config.action_mailer.delivery_method = :smtp
config.action_mailer.smtp_settings = {
  address: "127.0.0.1", port: 1025, user_name: "shop", password: "secret",
  authentication: :plain, enable_starttls_auto: false
}
```

## Django

```python
# settings.py
EMAIL_BACKEND = "django.core.mail.backends.smtp.EmailBackend"
EMAIL_HOST = "127.0.0.1"
EMAIL_PORT = 1025
EMAIL_HOST_USER = "shop"
EMAIL_HOST_PASSWORD = "secret"
EMAIL_USE_TLS = False
```

## Node (nodemailer)

```ts
import nodemailer from 'nodemailer'

const transport = nodemailer.createTransport({
  host: '127.0.0.1',
  port: 1025,
  secure: false,
  ignoreTLS: true,
  auth: { user: 'shop', pass: 'secret' },
})
```

## Go

```go
auth := smtp.PlainAuth("", "shop", "secret", "127.0.0.1")
err := smtp.SendMail("127.0.0.1:1025", auth, "app@example.com",
	[]string{"ada@example.com"}, []byte("Subject: Hi\r\n\r\nYour code is 424242.\r\n"))
```

`smtp.PlainAuth` sends the password to `127.0.0.1` without TLS, which Mailroom accepts when it runs without an auth file.

## PHP mail() and sendmail

PHP's `mail()`, cron and many tools call a local `sendmail`. `mailroom sendmail` takes the message on stdin like sendmail does and stores it, with no SMTP settings:

```ini
; php.ini
sendmail_path = "mailroom-sendmail -t -i --inbox shop"
```

`mailroom-sendmail` is the same binary under another name. Homebrew installs the link. Elsewhere, link it yourself ([install](install.md#release-archives)) or use `"mailroom sendmail -t -i --inbox shop"`. The command talks to the HTTP API, so `--url` or `MAILROOM_URL` points it at a server that is not on `http://127.0.0.1:8025`, and `--token-file` or `MAILROOM_TOKEN` carries the token. Flags are listed in [configuration](config.md#mailroom-sendmail).

## Logins and TLS

By default any login is accepted and the connection is plain. To test the login and TLS settings your app uses in production, start Mailroom with an auth file and TLS:

```sh
htpasswd -nbB shop s3cret > smtp-users
mailroom serve --smtp-auth-file smtp-users --smtp-tls starttls
```

- The auth file has one entry per line: `username:hash` or `username:hash:inbox`. The hash is bcrypt, as `htpasswd -nB` writes it, or `{PLAIN}password`. The third field sends that login's mail to another inbox. Empty lines and lines starting with `#` are skipped.
- With an auth file, mail needs a login. A wrong password is 535, and a missing login is 530.
- PLAIN and LOGIN work only inside TLS, unless you pass `--smtp-auth-allow-insecure`. CRAM-MD5 needs a `{PLAIN}` entry, because it signs with the password.
- `--smtp-tls starttls` offers STARTTLS on the SMTP port. `--smtp-tls implicit` expects TLS from the first byte, as port 465 does.
- Without `--smtp-tls-cert` and `--smtp-tls-key`, Mailroom makes a self-signed certificate at `<data dir>/tls/smtp-cert.pem`. Give it to your client as a trusted CA, or switch certificate checks off in the test config.

More on testing with these settings, and on making sends fail on purpose, is in the [testing guide](testing.md#test-your-real-smtp-settings).
