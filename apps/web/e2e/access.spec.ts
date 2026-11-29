import AxeBuilder from '@axe-core/playwright'
import { expect, test } from '@playwright/test'

import { E2E_TOKEN, TOKEN_URL } from './servers'

test.use({ baseURL: TOKEN_URL })

test('the API refuses requests without the token', async ({ request }) => {
  const bare = await request.get('/api/inboxes')
  expect(bare.status()).toBe(401)
  expect((await bare.json()).error.code).toBe('unauthorized')
  const bearer = await request.get('/api/openapi.json', { headers: { Authorization: `Bearer ${E2E_TOKEN}` } })
  expect(bearer.status()).toBe(200)
  expect((await request.get('/healthz')).status()).not.toBe(401)
})

for (const theme of ['dark', 'light'] as const) {
  test(`the UI asks for the token and signs in with it (${theme})`, async ({ page }) => {
    await page.addInitScript((mode) => localStorage.setItem('mailroom:color-mode', mode), theme)
    await page.goto('/')
    const prompt = page.locator('[data-demo="token-prompt"]')
    await expect(prompt).toBeVisible()
    const results = await new AxeBuilder({ page }).analyze()
    expect(results.violations.map((violation) => violation.id)).toEqual([])
    if (process.env.MAILROOM_E2E_SHOTS) {
      await page.screenshot({ path: `${process.env.MAILROOM_E2E_SHOTS}/token-prompt-${theme}-1440.png` })
    }

    await page.getByLabel('Access token').fill('wrong')
    await page.getByRole('button', { name: 'Sign in' }).click()
    await expect(page.getByRole('alert')).toHaveText('That token is not right.')
    const withError = await new AxeBuilder({ page }).analyze()
    expect(withError.violations.map((violation) => violation.id)).toEqual([])

    await page.getByLabel('Access token').fill(E2E_TOKEN)
    await page.getByRole('button', { name: 'Sign in' }).click()
    await expect(page.locator('[data-demo="app"]')).toBeVisible()
    const cookies = await page.context().cookies()
    expect(cookies.find((cookie) => cookie.name === 'mailroom_session')?.httpOnly).toBe(true)
  })
}
