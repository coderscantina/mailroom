import { describe, expect, it } from 'vitest'

import type { InboxSettings } from '~/generated'

import { toForm, toPatch, validate } from './form'

const settings: InboxSettings = {
  max_messages: 1000,
  max_age_hours: null,
  plus_address_tags: true,
  chaos: { mail_from: null, rcpt_to: { code: 451, probability: 100 }, auth: { code: 535, probability: 0 } },
}

describe('the inbox settings form', () => {
  it('round-trips settings, with an unset cap and a trigger at 0 percent switched off', () => {
    const form = toForm(settings)
    expect(form.maxAgeHours).toEqual({ on: false, value: '168' })
    expect(form.chaos.auth).toEqual({ on: false, code: '535', rate: '100' })
    expect(toPatch(form)).toEqual({ ...settings, chaos: { ...settings.chaos, auth: null } })
  })

  it('checks only the fields that are switched on', () => {
    const form = toForm(settings)
    form.maxMessages.value = '0'
    form.maxAgeHours.value = 'soon'
    form.chaos.rcpt_to = { on: true, code: '250', rate: '101' }
    form.chaos.mail_from = { on: false, code: '', rate: '' }
    expect(validate(form)).toEqual({ maxMessages: 'atLeastOne', 'rcpt_to.code': 'code', 'rcpt_to.rate': 'rate' })
    form.maxAgeHours.on = true
    expect(validate(form).maxAgeHours).toBe('atLeastOne')
  })
})
