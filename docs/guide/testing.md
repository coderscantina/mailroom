# Testing with Mailroom

Your app sends mail to Mailroom over SMTP. Your test then asks Mailroom's HTTP API for that mail: it waits for the next match, reads its code or link, or asserts on it. There are no helper packages. Every example below is a plain HTTP call, so it works from any language and test runner.

The examples use the defaults: SMTP on `127.0.0.1:1025` and the API on `http://127.0.0.1:8025`. The [API contract](../contracts/api.md#wait-and-assert) holds every parameter and limit.

## Point your app at Mailroom

Set the SMTP host to `127.0.0.1`, the port to `1025`, and the SMTP username to the inbox your test reads, for example `shop`. Any password works unless Mailroom runs with an auth file. An unknown inbox is created by its first mail. A mail with an `X-Inbox: shop` header goes to `shop` whatever the username says.

When Mailroom runs with `MAILROOM_TOKEN`, add `-H "Authorization: Bearer $MAILROOM_TOKEN"` to every call below.

## Test your real SMTP settings

To check the login and TLS settings your app uses in production, start Mailroom with an auth file and TLS:

```sh
htpasswd -nbB shop s3cret > smtp-users          # shop:$2y$05$...
echo 'ci:{PLAIN}pipeline:ci-mail' >> smtp-users  # for CRAM-MD5, with mail going to the inbox ci-mail
mailroom serve --smtp-auth-file smtp-users --smtp-tls starttls
```

- `--smtp-tls starttls` offers STARTTLS on the SMTP port. `--smtp-tls implicit` expects TLS from the first byte, as port 465 does.
- Without `--smtp-tls-cert` and `--smtp-tls-key`, Mailroom makes a self-signed certificate at `<data dir>/tls/smtp-cert.pem`. Hand that file to your client as a trusted CA, or switch certificate checks off in the test config.
- With an auth file, mail needs a login. PLAIN and LOGIN work only inside TLS unless you pass `--smtp-auth-allow-insecure`. CRAM-MD5 needs a `{PLAIN}` entry, because it signs with the password itself.

## Make sends fail on purpose

Chaos makes an inbox answer SMTP commands with an error, so you see how your app retries. Set it in the UI under the inbox menu, "Inbox settings", or over the API:

```sh
# Every RCPT TO of sessions that log in as shop fails with 451.
curl -s -X PATCH http://127.0.0.1:8025/api/inboxes/shop -H 'Content-Type: application/json' \
  -d '{ "chaos": { "rcpt_to": { "code": 451, "probability": 100 } } }'

# Off again.
curl -s -X PATCH http://127.0.0.1:8025/api/inboxes/shop -H 'Content-Type: application/json' -d '{ "chaos": {} }'
```

The triggers are `auth`, `mail_from` and `rcpt_to`, each with a code from 400 to 599 and a probability in percent. They apply from the next SMTP command, with no restart. Chaos follows the SMTP login, so an `X-Inbox` header does not pick it.

## The two calls you need

`GET /api/wait` holds the request until a matching mail arrives, then answers with it. It never polls: it listens to the server's live events.

- `inbox` is required. `q` narrows it down with the [search language](../contracts/api.md#search-language), for example `to:ada@example.com subject:reset`.
- `since` says which mail counts. The default `now` counts only mail that arrives after the request. Start the wait first, then trigger the mail, or pass `since=2m` when the mail may already be there.
- `extract=code` or `extract=link` waits for a mail that has a primary code or link, and puts it at the top level of the answer as `code` or `link`.
- `timeout` defaults to `10s`, at most `120s`. When it runs out, the answer is 408 with `error.code` `wait_timeout`.

`POST /api/assert` checks one expectation and always answers 200 with `{ pass, reason, matched, message_id }`. `reason` names what was expected and what was found, so a failing test explains itself. `expect` is one of `"none"`, `{ "count": 2 }`, `"has_code"`, `{ "has_link_kind": "reset" }`, `{ "subject_contains": "..." }` or `{ "body_contains": "..." }`. `within: "5s"` waits up to five seconds for the expectation to hold.

## curl

```sh
# The sign-in code of the newest mail to ada in the last two minutes.
curl -s "http://127.0.0.1:8025/api/wait?inbox=shop&q=to:ada@example.com&since=2m&extract=code" | jq -r .code

# The reset link, waiting up to 30 seconds for it.
curl -s "http://127.0.0.1:8025/api/wait?inbox=shop&extract=link&timeout=30s" | jq -r .link

# Every link of the newest message in the inbox, with its kind.
curl -s "http://127.0.0.1:8025/api/messages/latest/links?inbox=shop" | jq -r '.items[] | "\(.kind) \(.url)"'

# Assert that no mail went to bob.
curl -s -X POST http://127.0.0.1:8025/api/assert \
  -H 'Content-Type: application/json' \
  -d '{"inbox":"shop","q":"to:bob@example.com","expect":"none"}' | jq
```

`latest` works as the id on every `/api/messages/{id}` path and means the newest message, in `inbox` when given. `GET /api/messages/{id}/codes` lists the codes, primary first.

## Playwright

Start the wait before the click that sends the mail, so the default `since=now` cannot miss it.

```ts
import { expect, test } from '@playwright/test'

const MAILROOM = 'http://127.0.0.1:8025'

test('signs in with the emailed code', async ({ page, request }) => {
  await page.goto('/login')
  await page.getByLabel('Email').fill('ada@example.com')

  const mail = request.get(`${MAILROOM}/api/wait`, {
    params: { inbox: 'shop', q: 'to:ada@example.com', extract: 'code', timeout: '20s' },
    timeout: 25_000,
  })
  await page.getByRole('button', { name: 'Send code' }).click()

  const response = await mail
  expect(response.ok()).toBe(true)
  const { code } = (await response.json()) as { code: string }
  await page.getByLabel('Code').fill(code)
  await page.getByRole('button', { name: 'Sign in' }).click()
  await expect(page).toHaveURL('/dashboard')
})
```

## Vitest

Any `fetch` works. Here the mail has already been sent by the code under test, so the wait looks back two minutes.

```ts
import { expect, it } from 'vitest'

import { sendPasswordReset } from '../src/auth'

const MAILROOM = 'http://127.0.0.1:8025'

it('mails a reset link', async () => {
  await sendPasswordReset('ada@example.com')

  const params = new URLSearchParams({ inbox: 'shop', q: 'to:ada@example.com', since: '2m', extract: 'link' })
  const response = await fetch(`${MAILROOM}/api/wait?${params}`)
  expect(response.status).toBe(200)
  const { link } = (await response.json()) as { link: string }
  expect(link).toMatch(/\/password\/reset\//)

  const verdict = await fetch(`${MAILROOM}/api/assert`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ inbox: 'shop', q: 'to:ada@example.com', since: '2m', expect: { subject_contains: 'Reset' } }),
  }).then((answer) => answer.json())
  expect(verdict.pass, verdict.reason).toBe(true)
})
```

## Pest

Laravel's `Http` client calls the API. Set `MAIL_HOST=127.0.0.1`, `MAIL_PORT=1025` and `MAIL_USERNAME=shop` in `.env.testing`, and run the test against a real mailer, not `Mail::fake()`.

```php
use Illuminate\Support\Facades\Http;

const MAILROOM = 'http://127.0.0.1:8025';

it('mails a sign-in code', function () {
    $this->post('/login/code', ['email' => 'ada@example.com'])->assertRedirect();

    $code = Http::timeout(15)->get(MAILROOM.'/api/wait', [
        'inbox' => 'shop',
        'q' => 'to:ada@example.com',
        'since' => '2m',
        'extract' => 'code',
    ])->throw()->json('code');

    $this->post('/login/verify', ['email' => 'ada@example.com', 'code' => $code])
        ->assertRedirect('/dashboard');
});

it('sends nothing to unverified users', function () {
    $this->post('/newsletter/send')->assertOk();

    $verdict = Http::post(MAILROOM.'/api/assert', [
        'inbox' => 'shop',
        'q' => 'to:unverified@example.com',
        'since' => '2m',
        'within' => '3s',
        'expect' => 'none',
    ])->json();

    expect($verdict['pass'])->toBeTrue($verdict['reason']);
});
```

## The command line

`mailroom wait` is the same wait as a command, for shell scripts and CI steps that have no HTTP client at hand. It prints the matching mail, or with `--extract` only its code or link, so the output goes straight into a variable.

```sh
code=$(mailroom wait --inbox shop --query 'to:ada@example.com' --extract code --timeout 20s)
```

- `--since`, `--query`, `--count` and `--timeout` mean what `since`, `q`, `count` and `timeout` mean in the API. `--json` prints the API's answer instead.
- `--url` (or `MAILROOM_URL`) names the server when it is not on `http://127.0.0.1:8025`. `--token-file` (or `MAILROOM_TOKEN`) carries the access token.
- The exit code is 0 with a match, 124 when the timeout runs out and 1 on any other error, so `|| exit 1` or `set -e` fails the step when no mail came.

## Mail from sendmail

Apps that send through the local `sendmail` binary need no SMTP settings. `mailroom sendmail` reads the message from stdin, like sendmail does, and stores it in Mailroom. The binary also acts as sendmail when it is called `sendmail` or `mailroom-sendmail`. Homebrew links `mailroom-sendmail` for you.

```ini
; php.ini
sendmail_path = "mailroom-sendmail -t -i --inbox shop"
```

- `-t` reads the recipients from the message headers, `-i` keeps a lone dot from ending the message, and `-f <sender>` sets the envelope sender. PHP's `mail()` and most frameworks pass `-t -i` already.
- `--inbox <name>` picks the inbox. An `X-Inbox` header in the message wins, and without either the mail goes to `default`.
- It talks to the HTTP API, so `--url` or `MAILROOM_URL` points it at another server, and `--token-file` or `MAILROOM_TOKEN` supplies the token.

## Let an agent read the mail over MCP

Coding agents get the same tools as the API: wait for a message, read it, list its links and codes. The server speaks MCP at `http://127.0.0.1:8025/mcp` (streamable HTTP). For agents that start a process instead, `mailroom mcp` relays MCP between stdio and a running server.

For Claude Code, add either one to a project's `.mcp.json`:

```json
{
  "mcpServers": {
    "mailroom": { "type": "http", "url": "http://127.0.0.1:8025/mcp" }
  }
}
```

```json
{
  "mcpServers": {
    "mailroom": { "command": "mailroom", "args": ["mcp", "--url", "http://127.0.0.1:8025"] }
  }
}
```

Or from the shell: `claude mcp add --transport http mailroom http://127.0.0.1:8025/mcp`, or `claude mcp add mailroom -- mailroom mcp`.

With a token, pass `--token-file` to `mailroom mcp`, or set an `Authorization: Bearer` header on the HTTP entry. The [API contract](../contracts/api.md#mcp-tools) lists the tools. `release_message` shows up only when `config.toml` has a `[relay]` table.

## Keeping tests apart

- Give each test run its own inbox name, or its own recipient, and put it in `q`. Waits in different inboxes never see each other's mail.
- `count=3` waits for three matching mails and answers them oldest first.
- `DELETE /api/inboxes/{inbox}` clears an inbox between runs.
