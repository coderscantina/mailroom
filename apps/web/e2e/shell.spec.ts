import AxeBuilder from '@axe-core/playwright'
import { expect, type Page, test } from '@playwright/test'

import { inboxes, mockInboxes } from './fixtures'

// The Desktop Chrome device reports Windows, so `mod` is Control.

const unread = (page: Page, inbox: string) => page.locator(`[data-inbox="${inbox}"] [data-unread]`)

/** Waits until no animation runs, so axe measures colors after a dialog faded in. */
const settled = (page: Page) =>
  page.waitForFunction(() => document.getAnimations().every((animation) => animation.playState !== 'running'))

/** axe's violations on the page as it is now. */
async function violations(page: Page): Promise<string[]> {
  await settled(page)
  const results = await new AxeBuilder({ page }).analyze()
  return results.violations.map((violation) => `${violation.id}: ${violation.nodes.map((node) => node.target.join(' ')).join(', ')}`)
}

test.beforeEach(async ({ page }) => {
  await mockInboxes(page)
})

test('the sidebar lists inboxes with unread counts and a chaos marker', async ({ page }) => {
  await page.goto('/')
  await expect(unread(page, 'shop')).toHaveText('3')
  await expect(page.getByRole('link', { name: 'All inboxes 4 unread' })).toHaveAttribute('aria-current', 'page')
  await expect(page.getByRole('link', { name: /^billing\s*, Chaos is on/ })).toBeVisible()
  await expect(page.locator('[data-demo="list-empty"]')).toContainText('19 messages in all inboxes')

  await page.getByRole('link', { name: /^shop/ }).click()
  await expect(page).toHaveURL(/\/inboxes\/shop$/)
  await expect(page.getByPlaceholder('Search shop')).toBeVisible()
  await expect(page).toHaveTitle('shop · Mailroom')
})

test('search, the palette, g i and the help dialog work from the keyboard', async ({ page }) => {
  await page.goto('/')
  await expect(unread(page, 'shop')).toHaveText('3')

  await page.keyboard.press('/')
  await expect(page.locator('[data-demo="search"]')).toBeFocused()
  await page.keyboard.type('reset')
  await page.keyboard.press('Escape')
  await expect(page.locator('[data-demo="search"]')).not.toBeFocused()
  await expect(page.locator('[data-demo="search"]')).toHaveValue('')

  await page.keyboard.press('Control+k')
  await expect(page.getByRole('dialog')).toBeVisible()
  await expect(page.getByPlaceholder('Jump to an inbox or an action')).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).toBeHidden()

  await page.keyboard.press('g')
  await page.keyboard.press('i')
  const input = page.getByPlaceholder('Jump to an inbox', { exact: true })
  await expect(input).toBeFocused()
  await expect(page.getByRole('option', { name: /Switch to/ })).toHaveCount(0)
  await page.keyboard.type('bill')
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(/\/inboxes\/billing$/)
  await expect(page.getByRole('dialog')).toBeHidden()

  await page.keyboard.press('?')
  const help = page.getByRole('dialog', { name: 'Keyboard shortcuts' })
  await expect(help).toBeVisible()
  for (const row of ['Search messages', 'Clear search and leave the field', 'Jump to an inbox', 'Open the command palette']) {
    await expect(help.getByText(row, { exact: true })).toBeVisible()
  }
})

test('a live inbox.counts frame updates the sidebar without a reload', async ({ page }) => {
  // A mail arrives once the sidebar shows the first read: the server's counts change, then
  // the stream says so.
  let current = inboxes
  await mockInboxes(page, () => current)
  let arrive = () => {}
  const arrived = new Promise<void>((resolve) => (arrive = resolve))
  let streams = 0
  await page.route(/\/api\/events\?/, async (route) => {
    streams += 1
    if (streams > 1) return route.fulfill({ status: 200, contentType: 'text/event-stream', body: '' })
    await arrived
    current = inboxes.map((inbox) => (inbox.name === 'shop' ? { ...inbox, total: 13, unread: 4 } : inbox))
    const frame = 'id: e2e:1\nevent: inbox.counts\ndata: {"inbox":"shop","total":13,"unread":4}\n\n'
    return route.fulfill({ status: 200, contentType: 'text/event-stream', body: frame })
  })
  let loads = 0
  page.on('load', () => (loads += 1))

  await page.goto('/')
  await expect(unread(page, 'shop')).toHaveText('3')
  arrive()
  await expect(unread(page, 'shop')).toHaveText('4')
  await expect(page.getByRole('link', { name: 'All inboxes 5 unread' })).toBeVisible()
  expect(loads).toBe(1)
})

test('the real event stream answers with SSE through the guard', async ({ page }) => {
  await page.goto('/')
  const status = await page.evaluate(async () => {
    const controller = new AbortController()
    const response = await fetch('/api/events?topics=inboxes', { signal: controller.signal })
    const type = response.headers.get('content-type')
    controller.abort()
    return `${response.status} ${type}`
  })
  expect(status).toBe('200 text/event-stream')
})

test('panes resize and keep their widths', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.goto('/')
  const sidebar = page.locator('[data-demo="sidebar"]')
  await expect(sidebar).toHaveCSS('width', '264px')
  const handle = page.getByRole('separator', { name: 'Resize the sidebar' })
  const box = await handle.boundingBox()
  if (!box) throw new Error('no resize handle')
  await page.mouse.move(box.x + box.width / 2, box.y + 200)
  await page.mouse.down()
  await page.mouse.move(300, box.y + 200, { steps: 5 })
  await page.mouse.up()
  await expect(sidebar).toHaveCSS('width', '300px')

  const list = page.getByRole('separator', { name: 'Resize the message list' })
  await list.focus()
  await page.keyboard.press('ArrowRight')
  await expect(list).toHaveAttribute('aria-valuenow', '384')

  await page.reload()
  await expect(sidebar).toHaveCSS('width', '300px')
  await expect(page.getByRole('separator', { name: 'Resize the message list' })).toHaveAttribute('aria-valuenow', '384')
})

test('the appearance menu switches theme, accent and language', async ({ page }) => {
  await page.goto('/')
  await expect(page.locator('html')).toHaveClass(/dark/)
  await page.locator('[data-demo="appearance"]').click()
  await page.getByRole('menuitem', { name: 'Theme' }).click()
  await page.getByRole('menuitemradio', { name: 'Light' }).click()
  await expect(page.locator('html')).not.toHaveClass(/dark/)

  await page.locator('[data-demo="appearance"]').click()
  await page.getByRole('menuitem', { name: 'Accent' }).click()
  await page.getByRole('menuitemradio', { name: 'Emerald' }).click()
  await expect(page.locator('html')).toHaveAttribute('data-accent', 'emerald')

  await page.locator('[data-demo="appearance"]').click()
  await page.getByRole('menuitem', { name: 'Language' }).click()
  await page.getByRole('menuitemradio', { name: 'Deutsch' }).click()
  await expect(page.getByRole('link', { name: 'Alle Inboxen 4 ungelesen' })).toBeVisible()

  await page.reload()
  await expect(page.locator('html')).not.toHaveClass(/dark/)
  await expect(page.locator('html')).toHaveAttribute('data-accent', 'emerald')
  await expect(page.locator('html')).toHaveAttribute('lang', 'de')
})

test('under 768px the list and the reader are two steps, and the sidebar is a drawer', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/inboxes/shop')
  await expect(page.locator('[data-demo="list"]')).toBeVisible()
  await expect(page.locator('[data-demo="reader"]')).toBeHidden()
  await expect(page.locator('[data-demo="sidebar"]')).toBeHidden()

  await page.locator('[data-demo="open-drawer"]').click()
  const drawer = page.locator('[data-demo="drawer"]')
  await expect(drawer).toBeVisible()
  await drawer.getByRole('link', { name: /^billing/ }).click()
  await expect(drawer).toBeHidden()
  await expect(page).toHaveURL(/\/inboxes\/billing$/)

  await page.goto('/inboxes/shop/messages/01JDXK3M8Q2V7T5R9W4Y6Z0ABC')
  await expect(page.locator('[data-demo="list"]')).toBeHidden()
  await expect(page.locator('[data-demo="reader"]')).toBeVisible()
  await page.locator('[data-demo="back"]').click()
  await expect(page).toHaveURL(/\/inboxes\/shop$/)
  await expect(page.locator('[data-demo="list"]')).toBeVisible()
})

const widths = [1440, 1024, 768, 390]
const shots = process.env.MAILROOM_E2E_SHOTS

for (const theme of ['dark', 'light'] as const) {
  for (const width of widths) {
    test(`the shell passes axe without horizontal overflow in ${theme} at ${width}px`, async ({ page }) => {
      await page.addInitScript((mode) => localStorage.setItem('mailroom:color-mode', mode), theme)
      await page.setViewportSize({ width, height: width === 390 ? 844 : 900 })
      await page.goto('/inboxes/shop')
      await expect(unread(page, 'shop').first()).toBeAttached()
      await expect(page.locator('html')).toHaveClass(theme === 'dark' ? /dark/ : /^(?!.*dark)/)

      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
      expect(overflow).toBe(0)
      expect(await violations(page)).toEqual([])
      if (shots) await page.screenshot({ path: `${shots}/shell-${theme}-${width}.png` })

      if (width === 390) {
        await page.locator('[data-demo="open-drawer"]').click()
        await expect(page.locator('[data-demo="drawer"]')).toBeVisible()
        expect(await violations(page)).toEqual([])
        if (shots) await page.screenshot({ path: `${shots}/drawer-${theme}-${width}.png` })
      }
      if (width === 1440) {
        await page.keyboard.press('Control+k')
        await expect(page.getByRole('dialog')).toBeVisible()
        expect(await violations(page)).toEqual([])
        if (shots) await page.screenshot({ path: `${shots}/palette-${theme}-${width}.png` })
        await page.keyboard.press('Escape')
        await expect(page.getByRole('dialog')).toBeHidden()
        await page.keyboard.press('?')
        await expect(page.getByRole('dialog', { name: 'Keyboard shortcuts' })).toBeVisible()
        expect(await violations(page)).toEqual([])
        if (shots) await page.screenshot({ path: `${shots}/help-${theme}-${width}.png` })
      }
    })
  }
}

test('every inbox fixture is named in the sidebar', async ({ page }) => {
  await page.goto('/')
  for (const inbox of inboxes) await expect(page.locator(`[data-inbox="${inbox.name}"]`)).toBeVisible()
})
