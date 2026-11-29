import type { Page as BrowserPage, Route } from '@playwright/test'

import type { Info, InboxList, InboxSummary, MessageSummary, Page } from '../src/generated'

/**
 * Inbox data in the shapes the server sends. Milestone 02 builds the store; until then the
 * journeys answer these two reads in the browser and leave the rest to the real server.
 */
export const inboxes: InboxSummary[] = [
  { name: 'billing', total: 4, unread: 0, latest_at: '2026-11-28T18:22:00.000Z', chaos: true, created_at: '2026-11-20T09:00:00.000Z' },
  { name: 'default', total: 3, unread: 1, latest_at: '2026-11-29T08:10:00.000Z', chaos: false, created_at: '2026-11-20T09:00:00.000Z' },
  { name: 'shop', total: 12, unread: 3, latest_at: '2026-11-29T11:31:00.000Z', chaos: false, created_at: '2026-11-20T09:00:00.000Z' },
]

export const info: Info = {
  version: '0.0.0',
  git_sha: 'e2e',
  smtp: { addr: '127.0.0.1:1025', auth: false, tls: 'none' },
  http: { addr: '127.0.0.1:8025' },
  data_dir: '/tmp/mailroom',
  inbox_count: inboxes.length,
  message_count: 19,
  db_bytes: 4096,
  relay: null,
  token_required: false,
}

const json = (route: Route, body: unknown) =>
  route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) })

/**
 * Answers `/api/info` and `/api/inboxes` with the fixtures, reading `items` on every request
 * so a test can change what the server holds, and every message list with an empty page, so
 * mail other journeys sent does not show. `/api/events` stays real.
 */
export async function mockInboxes(page: BrowserPage, items: () => InboxSummary[] = () => inboxes): Promise<void> {
  await page.route('**/api/info', (route) => json(route, info))
  await page.route('**/api/inboxes', (route) => json(route, { items: items() } satisfies InboxList))
  const empty: Page<MessageSummary> = { items: [], next_cursor: null, total: 0 }
  await page.route(/\/api\/(inboxes\/[^/]+\/)?messages(\?|$)/, (route) => json(route, empty))
}
