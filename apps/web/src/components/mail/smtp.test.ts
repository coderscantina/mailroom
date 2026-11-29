import { describe, expect, it } from 'vitest'

import { smtpTarget } from './smtp'

describe('smtp target', () => {
  it('splits the bound address into host and port', () => {
    expect(smtpTarget('127.0.0.1:1025')).toEqual({ host: '127.0.0.1', port: '1025' })
    expect(smtpTarget('[::1]:2525')).toEqual({ host: '::1', port: '2525' })
  })

  it('turns a wildcard bind into the loopback address', () => {
    expect(smtpTarget('0.0.0.0:1025')).toEqual({ host: '127.0.0.1', port: '1025' })
    expect(smtpTarget('[::]:1025')).toEqual({ host: '127.0.0.1', port: '1025' })
  })
})
