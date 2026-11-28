import { formatAddress } from './format'
import type { Message } from './types'

/** The text part, as the mock has no separate one: subject, snippet and the links. */
export const textFor = (message: Message): string => {
  const code = message.codes.find((entry) => entry.primary)
  const lines = [message.snippet]
  if (code) lines.push('', `    ${code.value}`)
  if (message.links.length) lines.push('', ...message.links.map((link) => `${link.text}: ${link.url}`))
  return lines.join('\n')
}

export const headersFor = (message: Message): [string, string][] => {
  const date = new Date(message.receivedAt).toUTCString().replace('GMT', '+0000')
  const domain = message.from.address.split('@')[1] ?? 'localhost'
  return [
    ['Return-Path', `<${message.from.address}>`],
    ['Received', `from app (172.18.0.4) by mailroom with ESMTP id ${message.id}; ${date}`],
    ['Message-ID', `<${message.id.toLowerCase()}@${domain}>`],
    ['Date', date],
    ['Subject', message.subject],
    ['From', formatAddress(message.from)],
    ['To', message.to.map(formatAddress).join(', ')],
    ['X-Inbox', message.inbox],
    ['MIME-Version', '1.0'],
    ['Content-Type', 'multipart/alternative; boundary=_=_symfony_8c1e2f_=_'],
  ]
}

export const sourceFor = (message: Message): string =>
  [
    ...headersFor(message).map(([name, value]) => `${name}: ${value}`),
    '',
    '--_=_symfony_8c1e2f_=_',
    'Content-Type: text/plain; charset=utf-8',
    'Content-Transfer-Encoding: quoted-printable',
    '',
    textFor(message),
    '',
    '--_=_symfony_8c1e2f_=_',
    'Content-Type: text/html; charset=utf-8',
    'Content-Transfer-Encoding: quoted-printable',
    '',
    '<!doctype html>',
    '<html lang=3D"en"><head><meta charset=3D"utf-8">...',
    '--_=_symfony_8c1e2f_=_--',
  ].join('\n')
