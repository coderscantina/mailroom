import { describe, expect, it } from 'vitest'

import { normalizeTag, parseTags, tagChange } from './tags'

describe('tags', () => {
  it('normalizes names like the server', () => {
    expect(normalizeTag(' Nightly Build ')).toBe('nightly-build')
    expect(normalizeTag('._-v1.2_rc')).toBe('v1.2_rc')
    expect(normalizeTag('x'.repeat(70))).toHaveLength(64)
    expect(normalizeTag(' - ')).toBeNull()
  })

  it('splits a field at commas and drops duplicates', () => {
    expect(parseTags('Auth, otp,, auth ')).toEqual(['auth', 'otp'])
  })

  it('sends only what changed', () => {
    expect(tagChange(['a', 'b'], ['b', 'c'])).toEqual({ add: ['c'], remove: ['a'] })
  })
})
