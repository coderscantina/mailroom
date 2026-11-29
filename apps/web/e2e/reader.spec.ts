import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

import AxeBuilder from '@axe-core/playwright'
import { type APIRequestContext, expect, type Page, test } from '@playwright/test'

import type { MessageDetail, MessageSummary, Page as MessagePage } from '../src/generated'

import { OPEN_URL, SMTP_PORT } from './servers'
import { plainMail, sendMail } from './smtp'

const FIXTURES = join(import.meta.dirname, '../../../fixtures/mail')
/** Each run uses fresh inbox names, so a retry against the same server starts clean. */
const run = Date.now().toString(36)

async function ingest(request: APIRequestContext, raw: Buffer | string, inbox: string): Promise<MessageSummary> {
  const response = await request.post(`/api/messages?inbox=${inbox}`, {
    data: typeof raw === 'string' ? Buffer.from(raw.replace(/\r?\n/g, '\r\n')) : raw,
    headers: { 'Content-Type': 'message/rfc822' },
  })
  expect(response.status()).toBe(201)
  return (await response.json()) as MessageSummary
}

async function find(request: APIRequestContext, q: string): Promise<MessageSummary> {
  const response = await request.get(`/api/messages?q=${encodeURIComponent(q)}`)
  const page = (await response.json()) as MessagePage<MessageSummary>
  const first = page.items[0]
  if (!first) throw new Error(`no message matches ${q}`)
  return first
}

/**
 * Console errors of the app itself. The sandboxed mail frame logs what its policy blocks,
 * including the journeys' own init scripts, which Playwright injects into every frame.
 * WebKit gives those messages no frame URL, but only mail is served with a policy.
 */
function appErrors(page: Page): string[] {
  const errors: string[] = []
  const fromMail = (text: string, url: string) =>
    url.includes('/html') || /\/html'/.test(text) || /^Refused to .* Content Security Policy/.test(text)
  page.on('pageerror', (error) => errors.push(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error' && !fromMail(message.text(), message.location().url)) errors.push(message.text())
  })
  return errors
}

const rows = (page: Page) => page.locator('[data-id]')

/**
 * axe on the app once time-based animations end; the tab strip's scroll-driven fade never
 * does. The mail inside the frame is the sender's markup, not ours.
 */
async function violations(page: Page): Promise<string[]> {
  await page.waitForFunction(() =>
    document
      .getAnimations()
      .every((animation) => animation.playState !== 'running' || !(animation.timeline instanceof DocumentTimeline))
  )
  const results = await new AxeBuilder({ page }).exclude('[data-demo="html-frame"]').analyze()
  return results.violations.map((violation) => `${violation.id}: ${violation.nodes.map((node) => node.target.join(' ')).join(', ')}`)
}

test.describe.serial('the fixture corpus', () => {
  const inbox = `corpus-${run}`
  const ids = new Map<string, MessageSummary>()

  test.beforeAll(async ({ request }) => {
    for (const file of readdirSync(FIXTURES).filter((name) => name.endsWith('.eml')).sort()) {
      ids.set(file, await ingest(request, readFileSync(join(FIXTURES, file)), inbox))
    }
  })

  test('every fixture renders in the reader with no console errors', async ({ page }) => {
    test.setTimeout(180_000)
    const errors = appErrors(page)
    await page.addInitScript(() => {
      try {
        localStorage.setItem('mailroom:reader-tab', 'html')
      } catch {
        // The sandboxed mail frame has no storage.
      }
    })
    for (const [file, message] of ids) {
      await page.goto(`/inboxes/${message.inbox}/messages/${message.id}`)
      await expect(page.locator('[data-demo="reader-header"] h2'), file).toHaveText(message.subject || '(no subject)')
      if (message.has_html) {
        const frame = page.frameLocator('[data-demo="html-frame"]')
        await expect(frame.locator('body'), file).toBeAttached()
      }
      for (const tab of ['Source', 'Headers']) {
        await page.getByRole('tab', { name: tab }).click()
        await expect(page.locator(`[data-demo="${tab.toLowerCase()}"]`), file).toBeVisible()
      }
      if (message.attachment_count > 0) {
        await page.getByRole('tab', { name: /^Attachments/ }).click()
        await expect(page.locator('[data-demo="attachments"] li').first(), file).toBeVisible()
      }
    }
    expect(errors).toEqual([])
  })

  test('a search from the contract table returns the expected messages', async ({ page }) => {
    await page.goto(`/inboxes/${inbox}`)
    const search = page.locator('[data-demo="search"]')
    const expectRows = async (q: string, files: string[]) => {
      await search.fill(q)
      await expect(rows(page), q).toHaveCount(files.length)
      const shown = await rows(page).evaluateAll((links) => links.map((link) => link.getAttribute('data-id')))
      expect(shown.sort(), q).toEqual(files.map((file) => ids.get(file)?.id).sort())
    }
    await expectRows('has:attachment', [
      'attachment-encoded-filenames.eml',
      'attachment-mixed-inline-and-pdf.eml',
      'broken-truncated-base64.eml',
      'calendar-invite.eml',
      'nested-message-rfc822.eml',
    ])
    await expectRows('subject:reset', [
      'django-password-reset.eml',
      'laravel-password-reset.eml',
      'nested-message-rfc822.eml',
      'tracking-redirect-links.eml',
    ])
    await expectRows('tag:checkout', ['plus-address-tags.eml'])
    await expectRows('has:attachment -subject:fwd', [
      'attachment-encoded-filenames.eml',
      'attachment-mixed-inline-and-pdf.eml',
      'broken-truncated-base64.eml',
      'calendar-invite.eml',
    ])

    await search.fill('form:alice')
    const error = page.locator('[data-demo="search-error"]')
    await expect(error).toBeVisible()
    await expect(error.locator('mark')).toHaveText('form')
    await expect(search).toHaveAttribute('aria-invalid', 'true')
    await search.fill('subject:"order confirmed"')
    await expect(error).toBeHidden()
  })
})

test('no script in an HTML message runs', async ({ page, request }) => {
  const message = await ingest(
    request,
    [
      'From: attacker@e2e.test',
      'To: bob@e2e.test',
      'Subject: Scripted',
      'Content-Type: text/html; charset=utf-8',
      '',
      '<p id="probe">safe</p>',
      '<script>document.getElementById("probe").textContent = "ran"; parent.postMessage("ran", "*")</script>',
      '<img src="data:," onerror="document.getElementById(\'probe\').textContent = \'ran\'">',
      '<a href="javascript:parent.postMessage(\'ran\', \'*\')" id="link">click</a>',
    ].join('\n'),
    `scripts-${run}`
  )
  await page.addInitScript(() => {
    window.addEventListener('message', (event) => {
      if (event.data === 'ran') document.documentElement.dataset.scriptRan = 'true'
    })
  })
  await page.goto(`/messages/${message.id}`)
  const frame = page.frameLocator('[data-demo="html-frame"]')
  await expect(frame.locator('#probe')).toHaveText('safe')
  await frame.locator('#link').click()
  await page.waitForTimeout(300)
  await expect(frame.locator('#probe')).toHaveText('safe')
  await expect(page.locator('html')).not.toHaveAttribute('data-script-ran')
})

test('a hostile message loads nothing from the network until remote images are asked for', async ({
  page,
  context,
  request,
}) => {
  const tracker = 'http://tracker.e2e.test'
  const hits: string[] = []
  await context.route(`${tracker}/**`, (route) => {
    hits.push(new URL(route.request().url()).pathname)
    return route.fulfill({ status: 200, contentType: 'image/gif', body: Buffer.from('R0lGODlhAQABAAAAACw=', 'base64') })
  })
  // Everything a page can load or run, in the body and again in an HTML attachment.
  const hostile = [
    '<html><head>',
    `<meta http-equiv="refresh" content="0;url=${tracker}/refresh">`,
    `<link rel="stylesheet" href="${tracker}/style.css">`,
    `<link rel="prefetch" href="${tracker}/prefetch">`,
    `<style>@import url("${tracker}/import.css"); @font-face { font-family: x; src: url(${tracker}/font.woff2) }`,
    `body { font-family: x; background: url(${tracker}/background.gif) }</style>`,
    '</head><body>',
    '<p id="probe">safe</p>',
    `<img src="${tracker}/pixel.gif" alt="">`,
    `<img srcset="${tracker}/srcset.gif 2x" alt="">`,
    `<video src="${tracker}/video.mp4" poster="${tracker}/poster.gif" autoplay muted></video>`,
    `<audio src="${tracker}/audio.mp3" autoplay></audio>`,
    `<iframe src="${tracker}/frame"></iframe>`,
    `<object data="${tracker}/object"></object>`,
    `<embed src="${tracker}/embed">`,
    `<script src="${tracker}/script.js"></script>`,
    `<script>document.getElementById("probe").textContent = "ran"; fetch("${tracker}/fetch")</script>`,
    `<svg width="1" height="1"><image href="${tracker}/svg-image.gif" width="1" height="1"/></svg>`,
    `<form action="${tracker}/form"><input autofocus onfocus="this.form.submit()"></form>`,
    '</body></html>',
  ]
  const message = await ingest(
    request,
    [
      'From: attacker@e2e.test',
      'To: bob@e2e.test',
      'Subject: Hostile',
      'MIME-Version: 1.0',
      'Content-Type: multipart/mixed; boundary="b"',
      '',
      '--b',
      'Content-Type: text/html; charset=utf-8',
      '',
      ...hostile,
      '--b',
      'Content-Type: text/html; charset=utf-8',
      'Content-Disposition: attachment; filename="page.html"',
      '',
      ...hostile,
      '--b--',
    ].join('\n'),
    `hostile-${run}`
  )
  // Not even with remote images on. A prefetch is left out: the policy lets a resource hint
  // through once images may load, and it is one more GET to a URL the sender chose.
  const never = ['refresh', 'style.css', 'import.css', 'font.woff2', 'video.mp4', 'audio.mp3']
    .concat(['frame', 'object', 'embed', 'script.js', 'fetch', 'form'])
    .map((name) => `/${name}`)

  // The reader and each of its tabs.
  await page.goto(`/messages/${message.id}`)
  const frame = page.frameLocator('[data-demo="html-frame"]')
  await expect(frame.locator('#probe')).toHaveText('safe')
  for (const tab of await page.getByRole('tab').all()) {
    if (await tab.isEnabled()) await tab.click()
  }
  await page.getByRole('tab', { name: 'HTML' }).click()
  await expect(frame.locator('#probe')).toHaveText('safe')
  // The body and the attachment, each opened in a tab of its own.
  const detail = (await (await request.get(`/api/messages/${message.id}`)).json()) as MessageDetail
  const attachment = detail.attachments[0]?.part
  expect(attachment).toBeDefined()
  for (const path of ['html', `parts/${attachment}`]) {
    await page.goto(`/api/messages/${message.id}/${path}`)
    await expect(page.locator('#probe')).toHaveText('safe')
  }
  // Long enough for the refresh, the autoplay and every fetch a browser would start.
  await page.waitForTimeout(1000)
  expect(hits).toEqual([])

  await page.goto(`/messages/${message.id}`)
  await page.locator('[data-demo="remote-images"]').click()
  await expect(page.locator('[data-demo="html-frame"]')).toHaveAttribute('src', /remote=1/)
  await expect.poll(() => hits).toContain('/pixel.gif')
  await expect(frame.locator('#probe')).toHaveText('safe')
  await page.waitForTimeout(1000)
  expect(hits.filter((path) => never.includes(path))).toEqual([])
  console.log(`with remote images on, the frame loaded ${[...new Set(hits)].sort().join(' ')}`)
})

test('new mail appears within one frame of its event, without moving the selection', async ({ page }) => {
  const inbox = `live-${run}`
  expect(await sendMail(plainMail(inbox, 'First'))).toMatch(/^250/)
  await page.addInitScript(() => {
    // Notes when the stream delivers the frame, from a second reader of the same response.
    const original = window.fetch
    window.fetch = async (...args) => {
      const response = await original(...args)
      if (!String(args[0]).includes('/api/events') || !response.body) return response
      const [ours, app] = response.body.tee()
      void (async () => {
        const reader = ours.pipeThrough(new TextDecoderStream()).getReader()
        for (;;) {
          const { done, value } = await reader.read()
          if (done) return
          if (value.includes('"subject":"Second"')) window.__frameAt ??= performance.now()
        }
      })()
      return new Response(app, { status: response.status, headers: response.headers })
    }
  })
  await page.goto(`/inboxes/${inbox}`)
  await rows(page).first().click()
  await expect(rows(page).first()).toHaveAttribute('aria-current', 'true')
  await page.evaluate(() => {
    window.__selected = document.querySelector('[aria-current="true"]')
    new MutationObserver(() => {
      if (document.body.textContent?.includes('Second')) window.__rowAt ??= performance.now()
    }).observe(document.body, { childList: true, subtree: true, characterData: true })
  })

  expect(await sendMail(plainMail(inbox, 'Second'))).toMatch(/^250/)
  await expect(rows(page)).toHaveCount(2)
  const timing = await page.evaluate(() => ({
    frame: window.__frameAt,
    row: window.__rowAt,
    same: document.querySelector('[aria-current="true"]') === window.__selected,
  }))
  expect(timing.same).toBe(true)
  expect(timing.frame).toBeDefined()
  expect((timing.row ?? Infinity) - (timing.frame ?? 0)).toBeLessThan(1000 / 60)
  console.log(`row painted ${((timing.row ?? 0) - (timing.frame ?? 0)).toFixed(2)} ms after its frame arrived`)
  await expect(page.locator('[aria-current="true"]')).toContainText('First')
})

test('every action works from the keyboard', async ({ page }) => {
  const inbox = `keys-${run}`
  for (const subject of ['One', 'Two', 'Three']) expect(await sendMail(plainMail(inbox, subject))).toMatch(/^250/)
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.goto(`/inboxes/${inbox}`)
  await expect(rows(page)).toHaveCount(3)

  await page.keyboard.press('j')
  await expect(page.locator('[aria-current="true"]')).toContainText('Three')
  await page.keyboard.press('j')
  await expect(page.locator('[aria-current="true"]')).toContainText('Two')
  await page.keyboard.press('k')
  const current = page.locator('[aria-current="true"]')
  await expect(current).toContainText('Three')
  await expect(current).not.toContainText('Unread')

  await page.keyboard.press('u')
  await expect(current).toContainText('Unread')
  await page.keyboard.press('u')
  await expect(current).not.toContainText('Unread')

  await page.keyboard.press('3')
  await expect(page.getByRole('tab', { name: 'Source' })).toHaveAttribute('aria-selected', 'true')
  await page.keyboard.press('2')
  await expect(page.getByRole('tab', { name: 'Text' })).toHaveAttribute('aria-selected', 'true')

  await page.keyboard.press('x')
  await page.keyboard.press('j')
  await page.keyboard.press('x')
  await expect(page.locator('[data-demo="bulk-bar"]')).toContainText('2 picked')
  await page.keyboard.press('e')
  await expect(rows(page)).toHaveCount(1)
  await expect(rows(page).first()).toContainText('One')

  await page.keyboard.press('/')
  await expect(page.locator('[data-demo="search"]')).toBeFocused()
  await page.keyboard.press('Escape')

  await page.keyboard.press('Tab')
  const focused = page.locator(':focus')
  await expect(focused).toBeVisible()
  expect(await focused.evaluate((element) => getComputedStyle(element).outlineStyle)).not.toBe('none')

  await page.keyboard.press('?')
  const help = page.getByRole('dialog', { name: 'Keyboard shortcuts' })
  for (const row of ['Next message', 'Previous message', 'Mark read or unread', 'Pick or unpick the message', 'Delete the message, or the picked ones', 'Show the Source tab']) {
    await expect(help.getByText(row, { exact: true }).first()).toBeVisible()
  }
  await page.keyboard.press('Escape')

  // The app binds Cmd under a Mac user agent, as the WebKit project sends, and Ctrl elsewhere.
  const mod = (await page.evaluate(() => /mac/i.test(navigator.userAgent))) ? 'Meta' : 'Control'
  await page.keyboard.press(`${mod}+k`)
  await page.keyboard.type('Delete inbox')
  await page.keyboard.press('Enter')
  const confirm = page.getByRole('dialog', { name: `Delete the inbox ${inbox}?` })
  await expect(confirm).toBeVisible()
  await page.keyboard.press('Tab')
  await expect(confirm.getByRole('button', { name: 'Delete inbox' })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(`${OPEN_URL}/`)
  await expect(page.locator(`[data-inbox="${inbox}"]`)).toHaveCount(0)
})

test('links and codes show in their tab, and c and l copy the primary ones', async ({ page, context, browserName }) => {
  // Playwright grants clipboard access in Chromium only, so other engines skip the read back.
  const readable = browserName === 'chromium'
  if (readable) await context.grantPermissions(['clipboard-read', 'clipboard-write'])
  const copied = async (text: string) => {
    if (readable) await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(text)
  }
  const inbox = `extract-${run}`
  const mail =
    `X-Inbox: ${inbox}\nFrom: app@e2e.test\nTo: bob@e2e.test\nSubject: Reset your password\n\n` +
    'Your code is 482913.\n\nReset it here: https://shop.test/password/reset/7f3a9c2e1b5d4f60\n\nHome: https://shop.test/'
  expect(await sendMail(mail)).toMatch(/^250/)
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.goto(`/inboxes/${inbox}`)
  await rows(page).first().click()

  await expect(page.locator('[data-demo="copy-code"]')).toContainText('482913')
  await expect(page.locator('[data-demo="copy-link"]')).toContainText('Reset link')
  await page.keyboard.press('c')
  await copied('482913')
  await page.keyboard.press('l')
  await copied('https://shop.test/password/reset/7f3a9c2e1b5d4f60')

  await page.keyboard.press('6')
  const tab = page.locator('[data-demo="links-and-codes"]')
  await expect(tab.locator('[data-demo="extracted-code"]')).toHaveCount(1)
  const links = tab.locator('[data-demo="extracted-link"]')
  await expect(links).toHaveCount(2)
  await expect(links.first()).toContainText('Reset')
  await expect(links.first().locator('[data-demo="primary-marker"]')).toBeVisible()
  await expect(links.nth(1)).toContainText('Other')
  await expect(links.nth(1).locator('[data-demo="primary-marker"]')).toHaveCount(0)
  await links.nth(1).getByRole('button', { name: 'Copy link https://shop.test/' }).click()
  await copied('https://shop.test/')
})

test('mark all read and delete all clear an inbox from its menu', async ({ page }) => {
  const inbox = `menu-${run}`
  for (const subject of ['A', 'B']) expect(await sendMail(plainMail(inbox, subject))).toMatch(/^250/)
  await page.goto(`/inboxes/${inbox}`)
  await expect(page.locator(`[data-inbox="${inbox}"] [data-unread]`)).toHaveText('2')
  await page.locator('[data-demo="inbox-actions"]').click()
  await page.getByRole('menuitem', { name: 'Mark all read' }).click()
  await expect(page.locator(`[data-inbox="${inbox}"] [data-unread]`)).toHaveCount(0)
  await page.locator('[data-demo="inbox-actions"]').click()
  await page.getByRole('menuitem', { name: 'Delete all messages' }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Delete all messages' }).click()
  await expect(page.locator('[data-demo="list-empty"]')).toContainText(`No mail in ${inbox} yet`)
})

test.describe.serial('the demo data', () => {
  let reset: MessageSummary
  let signIn: MessageSummary

  test.beforeAll(async ({ request }) => {
    execFileSync('bun', ['../../scripts/demo-seed.ts', '--smtp', `127.0.0.1:${SMTP_PORT}`, '--http', OPEN_URL])
    reset = await find(request, 'inbox:shop subject:"reset your password"')
    signIn = await find(request, 'inbox:auth subject:"Your sign-in code"')
  })

  for (const theme of ['dark', 'light'] as const) {
    for (const width of [1440, 1024, 768, 390]) {
      test(`the list and the reader pass axe without overflow in ${theme} at ${width}px`, async ({ page }) => {
        const errors = appErrors(page)
        await page.addInitScript((mode) => {
          try {
            localStorage.setItem('mailroom:color-mode', mode)
          } catch {
            // The sandboxed mail frame has no storage.
          }
        }, theme)
        await page.setViewportSize({ width, height: width === 390 ? 844 : 900 })
        const overflow = () => page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)

        if (width === 390) {
          await page.goto('/')
          await expect(rows(page).first()).toBeVisible()
          expect(await overflow()).toBe(0)
          expect(await violations(page)).toEqual([])
        }
        await page.goto(`/messages/${reset.id}`)
        await expect(page.locator('[data-demo="reader-header"]')).toBeVisible()
        await expect(page.frameLocator('[data-demo="html-frame"]').locator('body')).toContainText('Reset your password')
        expect(await overflow()).toBe(0)
        expect(await violations(page)).toEqual([])
        await page.goto(`/messages/${signIn.id}`)
        await expect(page.locator('[data-demo="copy-code"]')).toBeVisible()
        expect(await overflow()).toBe(0)
        expect(await violations(page)).toEqual([])
        expect(errors).toEqual([])
      })
    }
  }

  test('the newsletter shows its images, and remote ones on request', async ({ page, request }) => {
    const newsletter = await find(request, 'inbox:shop subject:winter')
    await page.setViewportSize({ width: 1440, height: 900 })
    await page.goto(`/messages/${newsletter.id}`)
    const frame = page.frameLocator('[data-demo="html-frame"]')
    await expect(frame.locator('img[alt="Winter collection"]')).toHaveAttribute('src', /^data:image\/png;base64,/)
    await page.locator('[data-demo="remote-images"]').click()
    await expect(page.locator('[data-demo="html-frame"]')).toHaveAttribute('src', /remote=1/)
    await page.getByRole('radio', { name: 'Phone' }).click()
    await expect(page.locator('[data-demo="html-frame"]')).toHaveCSS('width', '390px')
    await page.getByRole('tab', { name: /^Attachments/ }).click()
    await expect(page.locator('[data-demo="attachments"] img')).toHaveCount(2)
  })
})

declare global {
  interface Window {
    __frameAt?: number
    __rowAt?: number
    __selected?: Element | null
  }
}
