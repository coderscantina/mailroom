import AxeBuilder from '@axe-core/playwright'
import { expect, test } from '@playwright/test'

import { SMTP_PORT } from './servers'

test.use({ permissions: ['clipboard-read', 'clipboard-write'] })

test('an empty inbox shows how to send to it, with the server real SMTP bind', async ({ page }) => {
  await page.goto('/inboxes/ghost')
  await expect(page.locator('[data-demo="list-empty"]')).toContainText('No mail in ghost yet')
  const guide = page.locator('[data-demo="inbox-guide"]')
  await expect(guide).toContainText('No mail in ghost yet')
  await expect(guide.locator('[data-value="host"]')).toHaveText('127.0.0.1')
  await expect(guide.locator('[data-value="port"]')).toHaveText(String(SMTP_PORT))
  await expect(guide.locator('[data-value="username"]')).toHaveText('ghost')
  await expect(guide).toContainText('accepts any password')

  await guide.getByRole('button', { name: 'Copy Port' }).click()
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(String(SMTP_PORT))

  await expect(guide.locator('[data-snippet="laravel"]')).toContainText(`MAIL_PORT=${SMTP_PORT}`)
  await expect(guide.locator('[data-snippet="laravel"]')).toContainText('MAIL_USERNAME=ghost')
  await guide.getByRole('tab', { name: 'Node' }).click()
  await expect(guide.locator('[data-snippet="node"]')).toContainText(`port: ${SMTP_PORT},`)
  await guide.getByRole('button', { name: 'Copy Node' }).click()
  expect(await page.evaluate(() => navigator.clipboard.readText())).toContain("user: 'ghost'")

  await page.waitForFunction(() => document.getAnimations().every((animation) => animation.playState !== 'running'))
  const results = await new AxeBuilder({ page }).analyze()
  expect(results.violations.map((violation) => violation.id)).toEqual([])
})
