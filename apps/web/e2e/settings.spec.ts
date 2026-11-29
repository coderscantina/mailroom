import AxeBuilder from '@axe-core/playwright'
import { expect, type Page, test } from '@playwright/test'

import { sendMail } from './smtp'

const mail = (subject: string) => `From: app@e2e.test\nTo: bob@e2e.test\nSubject: ${subject}\n\nHello`

/** Opens the settings of `inbox` through the list's inbox menu. */
async function openSettings(page: Page, inbox: string) {
  await page.goto(`/inboxes/${inbox}`)
  await page.locator('[data-demo="inbox-actions"]').click()
  await page.getByRole('menuitem', { name: 'Inbox settings' }).click()
  await expect(page).toHaveURL(new RegExp(`/inboxes/${inbox}/settings$`))
  await expect(page.getByRole('heading', { name: `Inbox settings ${inbox}` })).toBeVisible()
}

const save = async (page: Page) => {
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByRole('status')).toHaveText('Saved')
}

test('chaos switched on in the settings fails the next SMTP session of that inbox only', async ({ page }) => {
  expect(await sendMail(mail('Before chaos'), 'flaky')).toMatch(/^250/)
  expect(await sendMail(mail('Calm'), 'calm')).toMatch(/^250/)
  await openSettings(page, 'flaky')
  const marker = page.locator('[data-inbox="flaky"] [data-demo="chaos-marker"]')
  await expect(marker).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeDisabled()

  await page.getByRole('switch', { name: 'RCPT TO' }).click()
  await expect(page.getByLabel('Error code for RCPT TO')).toHaveValue('451')
  await expect(page.getByLabel('Failure rate for RCPT TO in percent')).toHaveValue('100')
  await expect(page.locator('[data-demo="chaos-notice"]')).toBeVisible()
  await save(page)
  await expect(marker).toBeVisible()
  await page.waitForFunction(() => document.getAnimations().every((animation) => animation.playState !== 'running'))
  expect((await new AxeBuilder({ page }).analyze()).violations.map((violation) => violation.id)).toEqual([])

  // No restart: the next session of this inbox is refused at RCPT TO, another inbox is not.
  expect(await sendMail(mail('During chaos'), 'flaky')).toMatch(/^451 4\.0\.0 Chaos/)
  expect(await sendMail(mail('Calm'), 'calm')).toMatch(/^250/)

  await page.getByRole('switch', { name: 'RCPT TO' }).click()
  await save(page)
  await expect(marker).toHaveCount(0)
  expect(await sendMail(mail('After chaos'), 'flaky')).toMatch(/^250/)
})

test('retention caps and plus-address tags are checked, saved and read back', async ({ page }) => {
  for (const subject of ['One', 'Two', 'Three']) expect(await sendMail(mail(subject), 'capped')).toMatch(/^250/)
  await openSettings(page, 'capped')
  const keep = page.getByRole('textbox', { name: 'Keep at most' })
  await expect(keep).toHaveValue('1000')

  await keep.fill('0')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText('Enter a whole number, 1 or more.')).toBeVisible()
  await expect(keep).toHaveAttribute('aria-invalid', 'true')

  await keep.fill('2')
  await page.getByRole('switch', { name: 'Delete after' }).click()
  await page.getByRole('switch', { name: 'Tag by plus-address' }).click()
  await expect(page.getByRole('textbox', { name: 'Delete after' })).toBeDisabled()
  await save(page)
  // The lower cap took the oldest message at once.
  await expect(page.locator('[data-inbox="capped"] [data-unread]')).toHaveText('2')

  await page.reload()
  await expect(page.getByRole('textbox', { name: 'Keep at most' })).toHaveValue('2')
  await expect(page.getByRole('switch', { name: 'Delete after' })).not.toBeChecked()
  await expect(page.getByRole('switch', { name: 'Tag by plus-address' })).not.toBeChecked()

  await page.locator('[data-demo="settings-back"]').click()
  await expect(page).toHaveURL(/\/inboxes\/capped$/)
})

test('the tag rules save on their own in the settings', async ({ page }) => {
  expect(await sendMail(mail('Invoice'), 'ruled')).toMatch(/^250/)
  await openSettings(page, 'ruled')
  const rules = page.locator('[data-demo="settings-rules"]')
  await rules.locator('[data-demo="rule-add"]').click()
  await rules.locator('[data-demo="rule-query"]').fill('subject:invoice')
  await rules.locator('[data-demo="rule-tags"]').fill('billing')
  await expect(page.locator('[data-demo="settings-save"]')).toBeDisabled()
  await rules.locator('[data-demo="rules-save"]').click()
  await expect(rules).toContainText('Saved')

  await page.reload()
  await expect(page.locator('[data-demo="settings-rules"] [data-demo="rule-query"]')).toHaveValue('subject:invoice')
})

test('the settings of an inbox that does not exist say so', async ({ page }) => {
  await page.goto('/inboxes/nobody-here/settings')
  await expect(page.locator('[data-demo="settings-missing"]')).toContainText('There is no inbox nobody-here')
})
