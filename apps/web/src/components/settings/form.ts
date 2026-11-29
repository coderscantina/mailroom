import type { ChaosSettings, InboxPatch, InboxSettings } from '~/generated'

/** The chaos triggers in the order an SMTP session meets them. */
export const triggerNames = ['auth', 'mail_from', 'rcpt_to'] as const satisfies readonly (keyof ChaosSettings)[]
export type TriggerName = (typeof triggerNames)[number]

/** The SMTP command each trigger fails. */
export const triggerCommands: Record<TriggerName, string> = { auth: 'AUTH', mail_from: 'MAIL FROM', rcpt_to: 'RCPT TO' }

/** A cap that can be switched off without losing what was typed. */
interface CapForm {
  on: boolean
  value: string
}

interface TriggerForm {
  on: boolean
  code: string
  rate: string
}

/** The settings as the form edits them: text in the fields, a switch beside each. */
export interface SettingsForm {
  maxMessages: CapForm
  maxAgeHours: CapForm
  plusAddressTags: boolean
  chaos: Record<TriggerName, TriggerForm>
}

export type FieldName = 'maxMessages' | 'maxAgeHours' | `${TriggerName}.code` | `${TriggerName}.rate`
export type FieldError = 'atLeastOne' | 'code' | 'rate'

/** What a switch that was off starts from: the caps of a new inbox, a temporary error every time. */
const DEFAULTS = {
  maxMessages: 1000,
  maxAgeHours: 168,
  code: { auth: 454, mail_from: 451, rcpt_to: 451 } satisfies Record<TriggerName, number>,
  rate: 100,
}

const cap = (value: number | null, fallback: number): CapForm => ({ on: value !== null, value: String(value ?? fallback) })

export function toForm(settings: InboxSettings): SettingsForm {
  const trigger = (name: TriggerName): TriggerForm => {
    const stored = settings.chaos[name]
    // A trigger at 0 percent never fires, which is off.
    const on = stored !== null && stored.probability > 0
    return { on, code: String(stored?.code ?? DEFAULTS.code[name]), rate: String(on ? stored.probability : DEFAULTS.rate) }
  }
  return {
    maxMessages: cap(settings.max_messages, DEFAULTS.maxMessages),
    maxAgeHours: cap(settings.max_age_hours, DEFAULTS.maxAgeHours),
    plusAddressTags: settings.plus_address_tags,
    chaos: { auth: trigger('auth'), mail_from: trigger('mail_from'), rcpt_to: trigger('rcpt_to') },
  }
}

/** The whole number in a field, or null when it holds anything else. */
const whole = (text: string): number | null => (/^\d+$/.test(text.trim()) ? Number(text) : null)

const within = (text: string, min: number, max: number): boolean => {
  const value = whole(text)
  return value !== null && value >= min && value <= max
}

/** The fields that are switched on and hold a value the server would refuse. */
export function validate(form: SettingsForm): Partial<Record<FieldName, FieldError>> {
  const errors: Partial<Record<FieldName, FieldError>> = {}
  for (const name of ['maxMessages', 'maxAgeHours'] as const) {
    if (form[name].on && !within(form[name].value, 1, 4_294_967_295)) errors[name] = 'atLeastOne'
  }
  for (const name of triggerNames) {
    const trigger = form.chaos[name]
    if (!trigger.on) continue
    if (!within(trigger.code, 400, 599)) errors[`${name}.code`] = 'code'
    if (!within(trigger.rate, 1, 100)) errors[`${name}.rate`] = 'rate'
  }
  return errors
}

/** The patch that stores a valid form: every key, so the form's state replaces the inbox's. */
export function toPatch(form: SettingsForm): Required<InboxPatch> {
  const trigger = (name: TriggerName) => {
    const { on, code, rate } = form.chaos[name]
    return on ? { code: Number(code), probability: Number(rate) } : null
  }
  return {
    max_messages: form.maxMessages.on ? whole(form.maxMessages.value) : null,
    max_age_hours: form.maxAgeHours.on ? whole(form.maxAgeHours.value) : null,
    plus_address_tags: form.plusAddressTags,
    chaos: { auth: trigger('auth'), mail_from: trigger('mail_from'), rcpt_to: trigger('rcpt_to') },
  }
}

export const chaosOn = (form: SettingsForm): boolean => triggerNames.some((name) => form.chaos[name].on)
