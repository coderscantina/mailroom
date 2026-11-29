import AxeBuilder from '@axe-core/playwright'
import { type APIRequestContext, expect, type Page, test } from '@playwright/test'

import type { MessageSummary, Page as MessagePage } from '../src/generated'

import { E2E_TOKEN, TOKEN_URL } from './servers'
import { plainMail, sendMail } from './smtp'

/** Each run uses fresh inbox names, so a retry against the same server starts clean. */
const run = Date.now().toString(36)
const inbox = `tags-${run}`
const shots = process.env.MAILROOM_E2E_SHOTS

async function ingest(request: APIRequestContext, raw: string, query: string): Promise<MessageSummary> {
  const response = await request.post(`/api/messages?inbox=${inbox}${query}`, {
    data: Buffer.from(raw.replace(/\r?\n/g, '\r\n')),
    headers: { 'Content-Type': 'message/rfc822' },
  })
  expect(response.status()).toBe(201)
  return (await response.json()) as MessageSummary
}

const mail = (subject: string, headers: string) =>
  `From: Shop <shop@example.test>\nTo: bob@example.test\nSubject: ${subject}\n${headers}\n\nHello, thanks for your order.`

/** Waits until time-based animations end; the tab strip's scroll-driven fade never does. */
const settle = (page: Page) =>
  page.waitForFunction(() =>
    document
      .getAnimations()
      .every((animation) => animation.playState !== 'running' || !(animation.timeline instanceof DocumentTimeline))
  )

async function shoot(page: Page, name: string): Promise<void> {
  if (!shots) return
  await settle(page)
  await page.screenshot({ path: `${shots}/${name}.png` })
}

async function violations(page: Page): Promise<string[]> {
  await settle(page)
  const results = await new AxeBuilder({ page }).exclude('[data-demo="html-frame"]').analyze()
  return results.violations.map((violation) => `${violation.id}: ${violation.nodes.map((node) => node.target.join(' ')).join(', ')}`)
}

const row = (page: Page, subject: string) => page.locator('[data-id]', { hasText: subject })
const sidebarTag = (page: Page, tag: string) => page.locator(`[data-tag="${tag}"]`)

test.describe.serial('tags, rules and release', () => {
  let receipt: MessageSummary

  test.beforeAll(async ({ request }) => {
    await ingest(request, mail('Welcome aboard', 'X-Tags: onboarding'), '')
    receipt = await ingest(request, mail('Your receipt', 'X-Tags: checkout, eu'), '&to=bob%40example.test')
  })

  test('a rule added in the UI tags the next matching message', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    await page.goto(`/inboxes/${inbox}`)
    await expect(row(page, 'Your receipt')).toBeVisible()
    await page.locator('[data-demo="inbox-actions"]').click()
    await page.locator('[data-demo="tag-rules"]').click()
    const dialog = page.locator('[data-demo="rules-dialog"]')
    await expect(dialog).toBeVisible()
    await dialog.locator('[data-demo="rule-add"]').click()
    await dialog.locator('[data-demo="rule-query"]').fill('form:shop')
    await dialog.locator('[data-demo="rule-tags"]').fill('Billing, invoices')
    await dialog.locator('[data-demo="rules-save"]').click()
    await expect(dialog.getByRole('alert')).toContainText('form')
    await dialog.locator('[data-demo="rule-query"]').fill('subject:invoice')
    await dialog.locator('[data-demo="rules-save"]').click()
    await expect(dialog.locator('[data-demo="rule-tags"]')).toHaveValue('billing, invoices')
    await expect(dialog).toContainText('Saved')
    await page.keyboard.press('Escape')

    expect(await sendMail(plainMail(inbox, 'Invoice 2026-118'))).toMatch(/^250 /)
    expect(await sendMail(plainMail(inbox, 'Shipping update'))).toMatch(/^250 /)
    await row(page, 'Invoice 2026-118').click()
    await expect(page.locator('[data-demo="reader-header"]')).toContainText('billing')
    await expect(sidebarTag(page, 'billing')).toContainText('1')
    await row(page, 'Shipping update').click()
    await expect(page.locator('[data-demo="reader-header"]')).not.toContainText('billing')
  })

  test('t edits the tags, and a sidebar tag narrows the list', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    await page.goto(`/inboxes/${inbox}/messages/${receipt.id}`)
    await expect(page.locator('[data-demo="reader-header"]')).toContainText('checkout')
    await page.keyboard.press('t')
    const editor = page.locator('[data-demo="tag-editor"]')
    await expect(editor).toBeVisible()
    await editor.getByRole('button', { name: 'Remove eu' }).click()
    await editor.locator('[data-demo="tag-input"]').fill('Smoke Test')
    await page.keyboard.press('Enter')
    await expect(editor.locator('[data-demo="tag-chip"]', { hasText: 'smoke-test' })).toBeVisible()
    await page.keyboard.press('Enter')
    await expect(editor).toBeHidden()
    const header = page.locator('[data-demo="reader-header"]')
    await expect(header).toContainText('smoke-test')
    await expect(header).not.toContainText(/\beu\b/)

    await expect(sidebarTag(page, 'smoke-test')).toContainText('1')
    await expect(sidebarTag(page, 'eu')).toHaveCount(0)
    await sidebarTag(page, 'checkout').click()
    await expect(page).toHaveURL(/q=tag(%3A|:)checkout$/)
    await expect(page.locator('[data-demo="search"]')).toHaveValue('tag:checkout')
    await expect(page.locator('[data-id]')).toHaveCount(1)
  })

  test('the release dialog checks the allowlist and shows the relay answer', async ({ page, request }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    // The SMTP envelope goes to bob@e2e.test, which the relay's allowlist does not take.
    expect(await sendMail(plainMail(inbox, 'Release me'))).toMatch(/^250 /)
    await page.goto(`/inboxes/${inbox}`)
    await row(page, 'Release me').click()
    await page.locator('[data-demo="reader-release"]').click()
    const dialog = page.locator('[data-demo="release-dialog"]')
    await expect(dialog.locator('[data-allowed="false"]')).toContainText('bob@e2e.test')
    await expect(dialog.locator('[data-demo="release-send"]')).toBeDisabled()
    await shoot(page, 'release-blocked-dark-1440')

    await dialog.locator('[data-demo="release-to"]').fill('qa@example.test')
    await expect(dialog.locator('[data-allowed="true"]')).toContainText('qa@example.test')
    await dialog.locator('[data-demo="release-send"]').click()
    await expect(dialog.locator('[data-demo="release-outcome"]')).toHaveAttribute('data-ok', 'true')
    await expect(dialog.locator('[data-demo="release-outcome"]')).toContainText('250')
    await shoot(page, 'release-sent-dark-1440')
    await page.keyboard.press('Escape')
    await expect(dialog).toBeHidden()
    await expect(page.locator('[data-demo="release-history"]')).toContainText('qa@example.test')
    await shoot(page, 'release-history-dark-1440')

    const relayed = await request.get(`${TOKEN_URL}/api/messages?q=${encodeURIComponent('subject:"release me"')}`, {
      headers: { Authorization: `Bearer ${E2E_TOKEN}` },
    })
    const page_ = (await relayed.json()) as MessagePage<MessageSummary>
    expect(page_.items.map((item) => item.subject)).toContain('[e2e] Release me')
  })

  for (const theme of ['dark', 'light'] as const) {
    for (const width of [1440, 1024, 768, 390]) {
      test(`tags, rules and release pass axe without overflow in ${theme} at ${width}px`, async ({ page }) => {
        await page.addInitScript((mode) => {
          try {
            localStorage.setItem('mailroom:color-mode', mode)
          } catch {
            // The sandboxed mail frame has no storage.
          }
        }, theme)
        await page.setViewportSize({ width, height: width === 390 ? 844 : 900 })
        const overflow = () => page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
        const check = async (name: string) => {
          expect(await overflow()).toBe(0)
          expect(await violations(page)).toEqual([])
          await shoot(page, `${name}-${theme}-${width}`)
        }

        // On a phone the list is its own step, and it holds the drawer button.
        const message = `/inboxes/${inbox}/messages/${receipt.id}`
        await page.goto(width < 768 ? `/inboxes/${inbox}?q=tag:checkout` : `${message}?q=tag:checkout`)
        await expect(page.locator('[data-id]').first()).toBeVisible()
        if (width < 1024) await page.locator('[data-demo="open-drawer"]').click()
        await expect(page.locator('[data-demo="sidebar-tags"]').last()).toBeVisible()
        await check('sidebar-tags')
        if (width < 1024) await page.keyboard.press('Escape')
        if (width < 768) await page.goto(message)
        await expect(page.locator('[data-demo="reader-header"]')).toBeVisible()

        await page.locator('[data-demo="reader-tags"]').click()
        await expect(page.locator('[data-demo="tag-editor"]')).toBeVisible()
        await check('tag-editor')
        await page.keyboard.press('Escape')

        await page.locator('[data-demo="reader-release"]').click()
        await expect(page.locator('[data-demo="release-dialog"]')).toBeVisible()
        await check('release')
        await page.keyboard.press('Escape')

        if (width < 768) await page.locator('[data-demo="back"]').click()
        await page.locator('[data-demo="inbox-actions"]').click()
        await page.locator('[data-demo="tag-rules"]').click()
        await expect(page.locator('[data-demo="rule"]').first()).toBeVisible()
        await check('rules')
      })
    }
  }
})
