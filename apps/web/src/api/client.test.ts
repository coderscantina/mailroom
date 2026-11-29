import { describe, expect, it } from 'vitest'

import { ApiClient, ApiError, parseFrames, type SseFrame } from './client'

describe('parseFrames', () => {
  it('reads id, event and data and keeps the unfinished tail', () => {
    const frames: SseFrame[] = []
    const rest = parseFrames(
      ': keepalive\n\nid: b:1\nevent: inbox.counts\ndata: {"inbox":"shop"}\n\nid: b:2\nevent: resync\ndata: {"to',
      (frame) => frames.push(frame)
    )
    expect(frames).toEqual([{ id: 'b:1', event: 'inbox.counts', data: '{"inbox":"shop"}' }])
    expect(rest).toBe('id: b:2\nevent: resync\ndata: {"to')
  })
})

describe('ApiClient', () => {
  it('turns an error body into an ApiError and reports 401', async () => {
    let unauthorized = 0
    const body = { error: { code: 'unauthorized', message: 'Token needed.', details: null } }
    const client = new ApiClient(async () => new Response(JSON.stringify(body), { status: 401 }))
    client.onUnauthorized(() => (unauthorized += 1))
    const error = await client.info().catch((caught: unknown) => caught)
    expect(error).toBeInstanceOf(ApiError)
    expect(error instanceof ApiError && error.code).toBe('unauthorized')
    expect(unauthorized).toBe(1)
  })

  it('gives a proxy page a code from its status', async () => {
    const client = new ApiClient(async () => new Response('<html>Bad gateway</html>', { status: 502 }))
    const error = await client.inboxes().catch((caught: unknown) => caught)
    expect(error instanceof ApiError && error.code).toBe('internal')
  })
})
