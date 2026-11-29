import { expect, test } from '@playwright/test'

import { plainMail, sendMail } from './smtp'

test('a message sent over SMTP updates the sidebar count without a reload', async ({ page }) => {
  await page.goto('/')
  expect(await sendMail(plainMail('live', 'Live'))).toMatch(/^250/)
  await expect(page.locator('[data-inbox="live"] [data-unread]')).toHaveText('1')
})
