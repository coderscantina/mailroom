// The client side of decision 0007, after V1Per apps/web/src/api/live.ts (fc5aadc, MIT per
// decision 0009): one stream per tab carries every followed topic, resumes with
// Last-Event-ID and retries with backoff.
import type { LiveEvents, MessageRef } from '~/generated'
import { liveEventNames } from '~/generated'

import { api, ApiError, type ApiClient, type SseFrame } from './client'

/** On a `message:<id>` topic these carry `{ id }` instead of `{ inbox, ids }`. */
type PerMessage = 'message.updated' | 'message.deleted'

/** A frame of `/api/events`, typed by its event name. */
export type LiveEvent = {
  [K in keyof LiveEvents]: { name: K; data: K extends PerMessage ? LiveEvents[K] | MessageRef : LiveEvents[K] }
}[keyof LiveEvents]

export interface LiveListener {
  event: (event: LiveEvent) => void
  /** The topic may have missed events: re-read it. Sent on a fresh stream and on `resync`. */
  reset: () => void
}

/** Topics one stream may carry (api.md, Limits). */
export const TOPICS_PER_STREAM = 32
const RETRY_FIRST_MS = 1000
const RETRY_MAX_MS = 30_000
/** Topic changes gather this long, so a view that follows several reopens once. */
export const REOPEN_DELAY_MS = 50

const isEventName = (name: string): name is keyof LiveEvents => liveEventNames.some((known) => known === name)

/** The topic a frame arrived on, from its name and data. Frames carry no topic field. */
export function topicOf(event: LiveEvent): string {
  switch (event.name) {
    case 'resync':
      return event.data.topic
    case 'inbox.created':
    case 'inbox.updated':
    case 'inbox.deleted':
    case 'inbox.counts':
      return 'inboxes'
    case 'inbox.changed':
    case 'message.added':
      return `inbox:${event.data.inbox}`
    case 'message.updated':
    case 'message.deleted':
      return 'ids' in event.data ? `inbox:${event.data.inbox}` : `message:${event.data.id}`
    case 'message.released':
    case 'message.link_checked':
      return `message:${event.data.id}`
  }
}

/** The live connection of one tab. `open` is the transport's `events`. */
export function createLive(open: ApiClient['events']) {
  const followed = new Map<string, Set<LiveListener>>()
  let close: (() => void) | null = null
  /** The topics of the last stream that opened, which a resume replays. */
  let carried = new Set<string>()
  let lastId: string | null = null
  let timer: ReturnType<typeof setTimeout> | null = null
  let delay = RETRY_FIRST_MS
  /** Set by a 401: nothing reconnects until `restart`. */
  let halted = false

  const resetTopic = (topic: string) => followed.get(topic)?.forEach((listener) => listener.reset())

  const receive = (frame: SseFrame) => {
    if (frame.id) lastId = frame.id
    if (!isEventName(frame.event)) return
    // The server is the types' source: both come from crates/api.
    const event = { name: frame.event, data: JSON.parse(frame.data) } as LiveEvent
    if (event.name === 'resync') return resetTopic(event.data.topic)
    followed.get(topicOf(event))?.forEach((listener) => listener.event(event))
  }

  const schedule = (ms: number) => {
    if (timer) clearTimeout(timer)
    timer = setTimeout(reopen, ms)
  }

  function reopen() {
    timer = null
    close?.()
    close = null
    const topics = [...followed.keys()].slice(0, TOPICS_PER_STREAM)
    if (halted || topics.length === 0) return
    const resumeFrom = lastId
    const previous = carried
    close = open(topics, resumeFrom, {
      open: () => {
        delay = RETRY_FIRST_MS
        carried = new Set(topics)
        // A resumed stream replays or resyncs what it carried before; anything else re-reads.
        for (const topic of topics) if (!resumeFrom || !previous.has(topic)) resetTopic(topic)
      },
      frame: receive,
      end: (error) => {
        close = null
        if (error instanceof ApiError && error.code === 'unauthorized') {
          halted = true
          return
        }
        schedule(delay)
        delay = Math.min(delay * 2, RETRY_MAX_MS)
      },
    })
  }

  return {
    /** Follows `topic` until the returned function is called. */
    follow(topic: string, listener: LiveListener): () => void {
      let listeners = followed.get(topic)
      if (!listeners) {
        listeners = new Set()
        followed.set(topic, listeners)
        schedule(REOPEN_DELAY_MS)
      }
      listeners.add(listener)
      return () => {
        listeners.delete(listener)
        if (listeners.size > 0 || followed.get(topic) !== listeners) return
        followed.delete(topic)
        schedule(REOPEN_DELAY_MS)
      }
    },
    /** Reconnects after a sign-in; every topic re-reads. */
    restart(): void {
      halted = false
      lastId = null
      delay = RETRY_FIRST_MS
      schedule(0)
    },
  }
}

/** The tab's live connection. */
export const live = createLive((topics, lastEventId, handlers) => api.events(topics, lastEventId, handlers))
