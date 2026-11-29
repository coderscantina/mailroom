import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'

import AxeBuilder from '@axe-core/playwright'
import { expect, test } from '@playwright/test'

import type { MessageSummary } from '../src/generated'

/** Each run uses a fresh inbox, so a retry against the same server starts clean. */
const inbox = `checks-${Date.now().toString(36)}`

test('the Checks tab shows the HTML check and runs the link check only on request', async ({ page, request }) => {
  // The links point at this server, so the journey sees every request the link check makes.
  const seen: string[] = []
  const target = createServer((req, res) => {
    seen.push(`${req.method} ${req.url}`)
    res.writeHead(req.url === '/missing' ? 404 : 200).end()
  })
  await new Promise<void>((resolve) => target.listen(0, '127.0.0.1', resolve))
  const base = `http://127.0.0.1:${(target.address() as AddressInfo).port}`

  const mail = [
    'From: Shop <shop@e2e.test>',
    'To: bob@e2e.test',
    'Subject: Checks journey',
    'Content-Type: text/html; charset=utf-8',
    '',
    `<div style="display:flex"><a href="${base}/ok">Fine</a> <a href="${base}/missing">Gone</a> <a href="${base}/reset?token=abc">Reset your password</a></div>`,
  ].join('\r\n')
  const response = await request.post(`/api/messages?inbox=${inbox}`, {
    data: Buffer.from(mail),
    headers: { 'Content-Type': 'message/rfc822' },
  })
  const message = (await response.json()) as MessageSummary

  await page.goto(`/inboxes/${inbox}/messages/${message.id}`)
  await page.getByRole('tab', { name: 'Checks' }).click()
  await expect(page.locator('[data-demo="html-score"]')).toBeVisible()
  await expect(page.locator('[data-demo="html-issue"]').filter({ hasText: 'display:flex' }).first()).toBeVisible()
  await expect(page.locator('[data-demo="link-result"]')).toHaveCount(0)
  expect(seen, 'opening the message and the tab sends nothing to its links').toEqual([])

  await page.locator('[data-demo="run-link-check"]').click()
  await expect(page.locator('[data-demo="link-result"]')).toHaveCount(3)
  await expect(page.locator('[data-demo="link-result"][data-ok="false"][data-skipped="false"]')).toContainText('404')
  const skippedRow = page.locator('[data-demo="link-result"][data-skipped="true"]')
  await expect(skippedRow).toContainText('Skipped')
  await expect(skippedRow).not.toContainText(' ms')
  await expect(page.locator('[data-demo="check-status"]')).toContainText('1 broken')
  expect(seen.map((line) => line.split(' ')[1]).sort(), 'the reset link got no request').toEqual(['/missing', '/missing', '/ok'])

  await page.locator('[data-demo="run-one-time"]').click()
  await expect(page.locator('[data-demo="link-result"][data-skipped="true"]')).toHaveCount(0)
  expect(seen.map((line) => line.split(' ')[1])).toContain('/reset?token=abc')

  const results = await new AxeBuilder({ page }).include('[data-demo="checks"]').analyze()
  expect(results.violations.map((violation) => violation.id)).toEqual([])
  target.close()
})
