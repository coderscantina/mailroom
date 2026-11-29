import { execFileSync } from 'node:child_process'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'

// The guide's Playwright pattern: start the wait, then trigger the mail, then read the link.
const MAILROOM = process.env.MAILROOM_URL ?? 'http://127.0.0.1:8025'
const APP = join(__dirname, '..', 'app', 'send.php')

test('a reset link arrives through the wait API', async ({ request }) => {
  const mail = request.get(`${MAILROOM}/api/wait`, {
    params: { inbox: 'shop', q: 'to:grace@example.com', extract: 'link', timeout: '20s' },
    timeout: 25_000,
  })
  await new Promise((resolve) => setTimeout(resolve, 200))
  const sent = execFileSync('php', [APP, 'shop', 'reset', 'grace@example.com']).toString().trim()

  const response = await mail
  expect(response.ok()).toBe(true)
  const { link, messages } = (await response.json()) as { link: string; messages: { subject: string }[] }
  expect(link).toBe(sent)
  expect(link).toMatch(/\/reset-password\/[0-9a-f]{64}\?email=grace%40example\.com$/)
  expect(messages[0]?.subject).toBe('Reset Password Notification')

  const kinds = await (await request.get(`${MAILROOM}/api/messages/latest/links`, { params: { inbox: 'shop' } })).json()
  expect(kinds.items.find((item: { url: string }) => item.url === sent)?.kind).toBe('reset')
})
