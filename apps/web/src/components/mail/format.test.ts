import { describe, expect, it } from 'vitest'

import type { MessageSummary } from '~/generated'

import { dayLabel, displayName, groupByDay } from './format'

const words = { today: 'Today', yesterday: 'Yesterday' }
const now = new Date(2026, 10, 29, 12, 0)

const message = (id: string, receivedAt: Date): MessageSummary => ({
  id,
  inbox: 'shop',
  received_at: receivedAt.toISOString(),
  date: null,
  message_id: null,
  from: { name: null, address: 'noreply@shop.test' },
  to: [],
  cc: [],
  bcc: [],
  reply_to: [],
  subject: '',
  snippet: '',
  size: 0,
  attachment_count: 0,
  link_count: 0,
  code_count: 0,
  has_html: false,
  read: false,
  tags: [],
})

describe('day labels', () => {
  it('names today and yesterday and dates the rest', () => {
    expect(dayLabel(new Date(2026, 10, 29, 0, 5).toISOString(), now, 'en-GB', words)).toBe('Today')
    expect(dayLabel(new Date(2026, 10, 28, 23, 59).toISOString(), now, 'en-GB', words)).toBe('Yesterday')
    expect(dayLabel(new Date(2026, 10, 25, 10, 0).toISOString(), now, 'en-GB', words)).toBe('Wednesday 25 November')
  })

  it('groups a newest-first list where the day changes', () => {
    const list = [
      message('3', new Date(2026, 10, 29, 11)),
      message('2', new Date(2026, 10, 29, 9)),
      message('1', new Date(2026, 10, 27, 9)),
    ]
    const groups = groupByDay(list, now, 'en-GB', words)
    expect(groups.map((group) => [group.label, group.messages.length])).toEqual([
      ['Today', 2],
      ['Friday 27 November', 1],
    ])
    expect(displayName(list[0]?.from ?? null)).toBe('noreply@shop.test')
  })
})
