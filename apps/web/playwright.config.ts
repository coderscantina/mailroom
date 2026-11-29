import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { defineConfig, devices } from '@playwright/test'

import { E2E_TOKEN, OPEN_PORT, OPEN_URL, SMTP_PORT, TOKEN_PORT, TOKEN_SMTP_PORT, TOKEN_URL } from './e2e/servers'

/**
 * Journeys against the real server serving this app's build (`bun run build` first): one
 * open server, and one with an access token for the token prompt. The open server releases
 * mail to the token server's SMTP, so the release journey has a relay.
 */
const serve = (http: number, smtp: number, config = '') =>
  `cargo run -q -p mailroom-server -- serve --data-dir ${mkdtempSync(join(tmpdir(), 'mailroom-e2e-'))} ` +
  `--http-bind 127.0.0.1:${http} --smtp-bind 127.0.0.1:${smtp} --web-dir apps/web/dist${config && ` --config ${config}`}`

/** A config file whose relay is the token server, which takes only `*@example.test`. */
function relayConfig(): string {
  const path = join(mkdtempSync(join(tmpdir(), 'mailroom-e2e-config-')), 'config.toml')
  writeFileSync(
    path,
    `[relay]\nhost = "127.0.0.1"\nport = ${TOKEN_SMTP_PORT}\ntls = "none"\n` +
      `allowed_recipients = ["*@example.test"]\nsubject_prefix = "[e2e]"\n`
  )
  return path
}

export default defineConfig({
  testDir: './e2e',
  fullyParallel: false,
  workers: 1,
  reporter: 'list',
  use: { baseURL: OPEN_URL, trace: 'retain-on-failure' },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
  webServer: [
    { command: serve(OPEN_PORT, SMTP_PORT, relayConfig()), cwd: '../..', url: `${OPEN_URL}/`, reuseExistingServer: false, timeout: 180_000 },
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
