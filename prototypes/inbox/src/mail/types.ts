/** The mock shape of a stored message, after docs/contracts/mail-model.md. */
export type LinkKind = 'verify' | 'reset' | 'magic' | 'unsubscribe' | 'other'

export interface Address {
  name?: string
  address: string
}

export interface MailLink {
  url: string
  text: string
  kind: LinkKind
  primary?: boolean
  /** HTTP status from the link check, when one ran. */
  status?: number
}

export interface MailCode {
  value: string
  confidence: 'high' | 'low'
  primary?: boolean
}

export interface Attachment {
  name: string
  type: string
  size: number
}

export interface HtmlCheck {
  /** Share of features supported across the client matrix, 0 to 100. */
  score: number
  failing: string[]
}

export interface Message {
  id: string
  inbox: string
  receivedAt: string
  from: Address
  to: Address[]
  subject: string
  snippet: string
  size: number
  unread: boolean
  tags: string[]
  attachments: Attachment[]
  links: MailLink[]
  codes: MailCode[]
  htmlCheck: HtmlCheck
  /** A full HTML body; messages without one render a generic template. */
  html?: string
}

export interface Inbox {
  name: string
  chaos: boolean
}

export const primaryCode = (message: Message): MailCode | undefined => message.codes.find((code) => code.primary)

export const primaryLink = (message: Message): MailLink | undefined => message.links.find((link) => link.primary)

export const brokenLinks = (message: Message): MailLink[] =>
  message.links.filter((link) => link.status !== undefined && link.status >= 400)

/** The HTML check fails below this score or when any link is broken. */
export const checkFailed = (message: Message): boolean =>
  message.htmlCheck.score < 80 || brokenLinks(message).length > 0
