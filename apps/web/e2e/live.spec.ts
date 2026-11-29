import { connect } from 'node:net'

import { expect, test } from '@playwright/test'

import { SMTP_PORT } from './servers'

/** Sends one message over a raw SMTP session; the `X-Inbox` header routes it to `inbox`. */
async function sendMail(inbox: string): Promise<string> {
  const socket = connect(SMTP_PORT, '127.0.0.1')
  socket.setEncoding('utf8')
  let buffer = ''
  const reply = () =>
    new Promise<string>((resolve) => {
      const check = () => {
        const line = buffer.split('\r\n').find((entry) => /^\d{3} /.test(entry))
        if (!line) return void socket.once('data', (chunk: string) => ((buffer += chunk), check()))
        buffer = buffer.slice(buffer.indexOf(line) + line.length + 2)
        resolve(line)
      }
      check()
    })
  const greeting = await reply()
  if (!greeting.startsWith('220')) {
    socket.destroy()
    return greeting
  }
  for (const command of ['EHLO e2e.test', 'MAIL FROM:<app@e2e.test>', 'RCPT TO:<bob@e2e.test>', 'DATA']) {
    socket.write(`${command}\r\n`)
    await reply()
  }
  socket.write(`X-Inbox: ${inbox}\r\nFrom: app@e2e.test\r\nTo: bob@e2e.test\r\nSubject: Live\r\n\r\nHello\r\n.\r\n`)
  const accepted = await reply()
  socket.end('QUIT\r\n')
  return accepted
}

test('a message sent over SMTP updates the sidebar count without a reload', async ({ page }) => {
  await page.goto('/')
  const greeting = await sendMail('live')
  test.skip(greeting.startsWith('421'), 'SMTP ingest arrives with milestone 02')
  expect(greeting).toMatch(/^250/)
  await expect(page.locator('[data-inbox="live"] [data-unread]')).toHaveText('1')
})
