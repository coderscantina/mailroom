import { describe, expect, it } from 'vitest'

import { dateLocale } from './date-locale'

describe('dateLocale', () => {
  it('keeps the UI language and takes the region and hour cycle from the system', () => {
    expect(dateLocale('en', { locale: 'de-AT', hourCycle: 'h23' })).toBe('en-AT-u-hc-h23')
    expect(dateLocale('de', { locale: 'en-US', hourCycle: 'h12' })).toBe('de-US-u-hc-h12')
  })

  it('fills in the region a bare system language implies', () => {
    expect(dateLocale('en', { locale: 'de', hourCycle: undefined })).toBe('en-DE')
  })
})
