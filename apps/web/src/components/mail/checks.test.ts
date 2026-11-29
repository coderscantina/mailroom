import { describe, expect, it } from 'vitest'

import type { LinkCheck } from '~/generated'

import { firstNames, statusChain } from './checks'

const result = (patch: Partial<LinkCheck>): LinkCheck => ({
  url: 'https://shop.test/a',
  ok: true,
  status: 200,
  final_url: null,
  redirects: [],
  error: null,
  skipped: false,
  ms: 20,
  ...patch,
})

describe('statusChain', () => {
  it('shows each redirect before the final status, and nothing without an answer', () => {
    expect(statusChain(result({}))).toBe('200')
    const redirects = [{ status: 301, url: 'https://shop.test/b' }]
    expect(statusChain(result({ redirects, final_url: 'https://shop.test/b' }))).toBe('301 → 200')
    expect(statusChain(result({ ok: false, status: null, error: 'dns' }))).toBeNull()
  })
})

describe('firstNames', () => {
  it('never hides a single name behind "and 1 more"', () => {
    expect(firstNames(['a', 'b', 'c', 'd'], 3)).toEqual({ shown: ['a', 'b', 'c', 'd'], more: 0 })
    expect(firstNames(['a', 'b', 'c', 'd', 'e'], 3)).toEqual({ shown: ['a', 'b', 'c'], more: 2 })
  })
})
