import { NOW } from './data'
import type { Address, Message } from './types'

const time = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' })
const day = new Intl.DateTimeFormat('en-GB', { weekday: 'long', day: 'numeric', month: 'long' })
const full = new Intl.DateTimeFormat('en-GB', { dateStyle: 'medium', timeStyle: 'medium' })

const dayKey = (date: Date) => date.toDateString()

export const formatTime = (iso: string): string => time.format(new Date(iso))

export const formatFull = (iso: string): string => full.format(new Date(iso))

export const dayLabel = (iso: string): string => {
  const date = new Date(iso)
  const yesterday = new Date(NOW)
  yesterday.setDate(NOW.getDate() - 1)
  if (dayKey(date) === dayKey(NOW)) return 'Today'
  if (dayKey(date) === dayKey(yesterday)) return 'Yesterday'
  return day.format(date)
}

/** "Today 14:31", "Yesterday 18:22" or "Wednesday, 25 November 10:15". */
export const formatWhen = (iso: string): string => `${dayLabel(iso)} ${formatTime(iso)}`

export interface DayGroup {
  label: string
  messages: Message[]
}

/** Messages arrive sorted newest first, so a group starts wherever the day changes. */
export const groupByDay = (list: Message[]): DayGroup[] =>
  list.reduce<DayGroup[]>((groups, message) => {
    const label = dayLabel(message.receivedAt)
    const last = groups.at(-1)
    if (last?.label === label) last.messages.push(message)
    else groups.push({ label, messages: [message] })
    return groups
  }, [])

export const displayName = (address: Address): string => address.name ?? address.address

export const formatAddress = (address: Address): string =>
  address.name ? `${address.name} <${address.address}>` : address.address

export const formatBytes = (bytes: number): string =>
  bytes < 1024 ? `${bytes} B` : bytes < 1024 ** 2 ? `${(bytes / 1024).toFixed(1)} KB` : `${(bytes / 1024 ** 2).toFixed(1)} MB`
