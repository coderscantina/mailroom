import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError, type StreamHandlers } from './client'
import { createLive, REOPEN_DELAY_MS, topicOf, type LiveEvent } from './live'

interface Opened {
  topics: readonly string[]
  lastEventId: string | null
  handlers: StreamHandlers
}

function harness() {
  const opened: Opened[] = []
  const live = createLive((topics, lastEventId, handlers) => {
    opened.push({ topics, lastEventId, handlers })
    return () => {}
  })
  const frame = (id: string, event: string, data: unknown) =>
    opened.at(-1)?.handlers.frame({ id, event, data: JSON.stringify(data) })
  return { live, opened, frame }
}

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

describe('topicOf', () => {
  it('finds the topic from the event name and data', () => {
    const cases: Array<[LiveEvent, string]> = [
      [{ name: 'inbox.counts', data: { inbox: 'shop', total: 1, unread: 1 } }, 'inboxes'],
      [{ name: 'inbox.changed', data: { inbox: 'shop' } }, 'inbox:shop'],
      [{ name: 'message.deleted', data: { inbox: 'shop', ids: ['01A'] } }, 'inbox:shop'],
      [{ name: 'message.deleted', data: { id: '01A' } }, 'message:01A'],
      [{ name: 'resync', data: { topic: 'inbox:shop' } }, 'inbox:shop'],
    ]
    for (const [event, topic] of cases) expect(topicOf(event)).toBe(topic)
  })
})

describe('createLive', () => {
  it('opens one stream, resets on a fresh open and dispatches by topic', () => {
    const { live, opened, frame } = harness()
    const events: string[] = []
    let resets = 0
    live.follow('inboxes', { event: (event) => events.push(event.name), reset: () => (resets += 1) })
    live.follow('inbox:shop', { event: (event) => events.push(`shop ${event.name}`), reset: () => {} })
    vi.advanceTimersByTime(REOPEN_DELAY_MS)
    expect(opened).toHaveLength(1)
    expect(opened[0]?.topics).toEqual(['inboxes', 'inbox:shop'])

    opened[0]?.handlers.open()
    expect(resets).toBe(1)
    frame('b:1', 'inbox.counts', { inbox: 'shop', total: 2, unread: 1 })
    frame('b:2', 'inbox.changed', { inbox: 'shop' })
    frame('b:3', 'resync', { topic: 'inboxes' })
    expect(events).toEqual(['inbox.counts', 'shop inbox.changed'])
    expect(resets).toBe(2)
  })

  it('reconnects with Last-Event-ID and backs off, and stops on 401', () => {
    const { live, opened, frame } = harness()
    let resets = 0
    live.follow('inboxes', { event: () => {}, reset: () => (resets += 1) })
    vi.advanceTimersByTime(REOPEN_DELAY_MS)
    opened[0]?.handlers.open()
    frame('b:7', 'inbox.created', { inbox: 'shop' })
    opened[0]?.handlers.end(null)

    vi.advanceTimersByTime(999)
    expect(opened).toHaveLength(1)
    vi.advanceTimersByTime(1)
    expect(opened[1]?.lastEventId).toBe('b:7')
    opened[1]?.handlers.open()
    expect(resets).toBe(1)

    opened[1]?.handlers.end(new ApiError(401, { error: { code: 'unauthorized', message: '', details: null } }))
    vi.advanceTimersByTime(60_000)
    expect(opened).toHaveLength(2)
    live.restart()
    vi.advanceTimersByTime(0)
    expect(opened[2]?.lastEventId).toBeNull()
  })
})
