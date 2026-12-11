import type { Address, MessageSummary } from '~/generated'

/** The words a day label uses for the two nearest days, already translated. */
export interface DayWords {
  today: string
  yesterday: string
}

const dayKey = (date: Date) => date.toDateString()

/** `14:31`, or `02:31 PM` where the locale counts 12 hours. */
export const formatTime = (iso: string, locale: string): string =>
  new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit' }).format(new Date(iso))

/** "Today", "Yesterday" or "Wednesday, 25 November", in the local zone. */
export function dayLabel(iso: string, now: Date, locale: string, words: DayWords): string {
  const date = new Date(iso)
  const yesterday = new Date(now)
  yesterday.setDate(now.getDate() - 1)
  if (dayKey(date) === dayKey(now)) return words.today
  if (dayKey(date) === dayKey(yesterday)) return words.yesterday
  return new Intl.DateTimeFormat(locale, { weekday: 'long', day: 'numeric', month: 'long' }).format(date)
}

/** "Today 14:31", "Yesterday 18:22" or "Wednesday, 25 November 10:15". */
export const formatWhen = (iso: string, now: Date, locale: string, words: DayWords): string =>
  `${dayLabel(iso, now, locale, words)} ${formatTime(iso, locale)}`

export interface DayGroup {
  label: string
  messages: MessageSummary[]
}

/** Messages arrive newest first, so a group starts wherever the day changes. */
export function groupByDay(list: MessageSummary[], now: Date, locale: string, words: DayWords): DayGroup[] {
  return list.reduce<DayGroup[]>((groups, message) => {
    const label = dayLabel(message.received_at, now, locale, words)
    const last = groups.at(-1)
    if (last?.label === label) last.messages.push(message)
    else groups.push({ label, messages: [message] })
    return groups
  }, [])
}

/** The sender's name, else the address, else nothing. */
export const displayName = (address: Address | null): string => address?.name ?? address?.address ?? ''

/** `512 B`, `14.2 KB`, `3.1 MB`. */
export const formatBytes = (bytes: number): string =>
  bytes < 1024 ? `${bytes} B` : bytes < 1024 ** 2 ? `${(bytes / 1024).toFixed(1)} KB` : `${(bytes / 1024 ** 2).toFixed(1)} MB`

/** `Name <address>`, or the address alone. */
export const formatAddress = (address: Address): string =>
  address.name ? `${address.name} <${address.address}>` : address.address
