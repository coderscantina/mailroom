import { describe, expect, it } from 'vitest'

import { allowed, parseRecipients } from './release'

describe('release', () => {
  it('matches the allowlist like the server', () => {
    const patterns = ['*@example.test', 'qa+*@corp.test']
    expect(allowed(patterns, 'Bob@Example.TEST')).toBe(true)
    expect(allowed(patterns, 'qa+eu@corp.test')).toBe(true)
    expect(allowed(patterns, 'qa@corp.test')).toBe(false)
    expect(allowed(patterns, 'bob@example.test.evil')).toBe(false)
    expect(allowed([], 'anyone@anywhere.test')).toBe(false)
    expect(allowed(['*'], 'anyone@anywhere.test')).toBe(true)
  })

  it('splits recipients at commas, spaces and line breaks', () => {
    expect(parseRecipients('a@x.test, b@x.test\nc@x.test;a@x.test')).toEqual(['a@x.test', 'b@x.test', 'c@x.test'])
  })
})
