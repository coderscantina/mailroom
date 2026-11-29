import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { defineConfig, devices } from '@playwright/test'

import { E2E_TOKEN, OPEN_PORT, OPEN_URL, SMTP_PORT, TOKEN_PORT, TOKEN_SMTP_PORT, TOKEN_URL } from './e2e/servers'

/**
 * Journeys against the real server serving this app's build (`bun run build` first): one
 * open server, and one with an access token for the token prompt.
 */
const serve = (http: number, smtp: number) =>
  `cargo run -q -p mailroom-server -- serve --data-dir ${mkdtempSync(join(tmpdir(), 'mailroom-e2e-'))} ` +
  `--http-bind 127.0.0.1:${http} --smtp-bind 127.0.0.1:${smtp} --web-dir apps/web/dist`

export default defineConfig({
  testDir: './e2e',
  fullyParallel: false,
  workers: 1,
  reporter: 'list',
  use: { baseURL: OPEN_URL, trace: 'retain-on-failure' },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
  webServer: [
    { command: serve(OPEN_PORT, SMTP_PORT), cwd: '../..', url: `${OPEN_URL}/`, reuseExistingServer: false, timeout: 180_000 },
    {
      command: serve(TOKEN_PORT, TOKEN_SMTP_PORT),
      cwd: '../..',
      url: `${TOKEN_URL}/`,
      reuseExistingServer: false,
      timeout: 180_000,
      env: { MAILROOM_TOKEN: E2E_TOKEN },
    },
  ],
})
