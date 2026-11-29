// Sends the demo mail to a running Mailroom over SMTP: three inboxes picked by the SMTP AUTH
// username, with a password reset, sign-in codes, a receipt with a PDF, a newsletter with
// images and a broken link, a report with attachments and a German message. Then it marks a
// few messages read over HTTP, so the list shows both kinds of rows.
//
//   bun scripts/demo-seed.ts [--smtp 127.0.0.1:1025] [--http http://127.0.0.1:8025]
import { connect } from 'node:net'
import { deflateSync } from 'node:zlib'

const arg = (name: string, fallback: string) => {
  const at = Bun.argv.indexOf(`--${name}`)
  return at > 0 && Bun.argv[at + 1] ? Bun.argv[at + 1] : fallback
}
const [smtpHost = '127.0.0.1', smtpPort = '1025'] = arg('smtp', '127.0.0.1:1025').split(':')
const http = arg('http', 'http://127.0.0.1:8025')

interface Part {
  type: string
  body: string | Uint8Array
  filename?: string
  cid?: string
}

interface Mail {
  inbox: string
  from: string
  to: string
  subject: string
  /** Minutes before now, for the Date header. */
  ago: number
  text?: string
  html?: string
  /** cid images the HTML references. */
  related?: Part[]
  attachments?: Part[]
  headers?: string[]
}

// Images and documents, made here so the seed needs no files.

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
  return c >>> 0
})
const crc32 = (bytes: Uint8Array) => {
  let c = 0xffffffff
  for (const byte of bytes) c = (crcTable[(c ^ byte) & 0xff] ?? 0) ^ (c >>> 8)
  return (c ^ 0xffffffff) >>> 0
}

/** A PNG of `width` by `height`, colored by `pixel`. */
function png(width: number, height: number, pixel: (x: number, y: number) => [number, number, number]): Uint8Array {
  const chunk = (type: string, data: Uint8Array) => {
    const out = new Uint8Array(12 + data.length)
    const view = new DataView(out.buffer)
    view.setUint32(0, data.length)
    out.set(new TextEncoder().encode(type), 4)
    out.set(data, 8)
    view.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)))
    return out
  }
  const header = new Uint8Array(13)
  const view = new DataView(header.buffer)
  view.setUint32(0, width)
  view.setUint32(4, height)
  header.set([8, 2, 0, 0, 0], 8)
  const rows = new Uint8Array(height * (width * 3 + 1))
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) rows.set(pixel(x, y), y * (width * 3 + 1) + 1 + x * 3)
  }
  const parts = [
    new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(rows)),
    chunk('IEND', new Uint8Array()),
  ]
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  let at = 0
  for (const part of parts) {
    out.set(part, at)
    at += part.length
  }
  return out
}

const mix = (a: number, b: number, t: number) => Math.round(a + (b - a) * t)
const logo = png(96, 96, (x, y) => ((x - 48) ** 2 + (y - 48) ** 2 < 40 ** 2 ? [79, 70, 229] : [255, 255, 255]))
const hero = png(600, 220, (x, y) => [mix(30, 99, x / 600), mix(41, 102, y / 220), mix(59, 241, x / 600)])
const chart = png(480, 240, (x, y) => {
  const bar = Math.floor(x / 60)
  const top = 240 - [120, 150, 90, 180, 200, 160, 210, 230][bar]!
  return x % 60 > 8 && y > top ? [16, 185, 129] : [248, 250, 252]
})

/** A one-page PDF with a few lines of text. */
function pdf(lines: string[]): string {
  const text = lines.map((line, index) => `BT /F1 12 Tf 72 ${720 - index * 20} Td (${line}) Tj ET`).join('\n')
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>',
    `<< /Length ${text.length} >>\nstream\n${text}\nendstream`,
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
  ]
  let out = '%PDF-1.4\n'
  const offsets = objects.map((object, index) => {
    const offset = out.length
    out += `${index + 1} 0 obj\n${object}\nendobj\n`
    return offset
  })
  const xref = out.length
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`
  out += offsets.map((offset) => `${String(offset).padStart(10, '0')} 00000 n \n`).join('')
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`
  return out
}

// The HTML frame shop mail is built in.

const frame = (brand: string, body: string, footer = '') => `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"></head>
<body style="margin:0;padding:0;background:#f3f4f6;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif;color:#1f2937;">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="background:#f3f4f6;padding:40px 16px;"><tr><td align="center">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:560px;">
<tr><td style="padding:0 4px 20px;font-size:16px;font-weight:600;color:#111827;">${brand}</td></tr>
<tr><td style="background:#ffffff;border:1px solid #e5e7eb;border-radius:12px;padding:36px;">${body}</td></tr>
<tr><td style="padding:20px 4px 0;font-size:12px;line-height:18px;color:#6b7280;">${brand} GmbH, Mariahilfer Straße 1, 1060 Wien${footer}</td></tr>
</table></td></tr></table></body></html>`

const button = (href: string, label: string) =>
  `<p style="margin:24px 0;"><a href="${href}" style="display:inline-block;background:#4f46e5;color:#ffffff;text-decoration:none;font-weight:600;padding:12px 20px;border-radius:8px;">${label}</a></p>`

const p = (text: string) => `<p style="margin:0 0 16px;font-size:15px;line-height:24px;color:#374151;">${text}</p>`
const h1 = (text: string) => `<h1 style="margin:0 0 12px;font-size:22px;line-height:30px;color:#111827;">${text}</h1>`
const code = (value: string) =>
  `<div style="background:#f3f4f6;border-radius:10px;padding:20px 0;text-align:center;font-size:34px;font-weight:700;letter-spacing:0.3em;color:#111827;">${value}</div>`

// The demo mail, oldest first.

const mails: Mail[] = [
  {
    inbox: 'reports',
    from: 'Cron <cron@build.northwind.test>',
    to: 'ops@northwind.test',
    subject: 'Nightly backup finished',
    ago: 300,
    text: 'The nightly backup of db-eu-1 finished at 03:12 UTC.\n\nSize: 4.2 GB\nDuration: 11 min 40 s\nChecksum: 5f2c9a1e\n\nNo action needed.\n',
  },
  {
    inbox: 'shop',
    from: 'Northwind <orders@northwind.test>',
    to: 'Priya Natarajan <priya@example.com>',
    subject: 'Your Northwind order 10042 is confirmed',
    ago: 240,
    text: 'Hi Priya,\n\nthanks for your order 10042. Your receipt is attached as a PDF.\n\n1x Merino hoodie, size M    89.00 EUR\n1x Trail socks, 3 pack       24.00 EUR\nShipping                      0.00 EUR\nTotal                       113.00 EUR\n\nTrack your parcel: https://northwind.test/orders/10042/tracking\n',
    html: frame(
      'Northwind',
      h1('Thanks for your order') +
        p('Hi Priya, your order <strong>10042</strong> is confirmed. Your receipt is attached.') +
        `<table role="presentation" width="100%" style="font-size:14px;line-height:22px;color:#374151;border-collapse:collapse;">
<tr><td>Merino hoodie, size M</td><td align="right">89.00 EUR</td></tr>
<tr><td>Trail socks, 3 pack</td><td align="right">24.00 EUR</td></tr>
<tr><td>Shipping</td><td align="right">0.00 EUR</td></tr>
<tr><td style="border-top:1px solid #e5e7eb;padding-top:8px;font-weight:600;">Total</td><td align="right" style="border-top:1px solid #e5e7eb;padding-top:8px;font-weight:600;">113.00 EUR</td></tr></table>` +
        button('https://northwind.test/orders/10042/tracking', 'Track your parcel')
    ),
    attachments: [
      {
        type: 'application/pdf',
        filename: 'receipt-10042.pdf',
        body: pdf(['Northwind GmbH', 'Receipt for order 10042', 'Merino hoodie 89.00 EUR', 'Trail socks 24.00 EUR', 'Total 113.00 EUR']),
      },
    ],
  },
  {
    inbox: 'reports',
    from: 'Analytics <reports@northwind.test>',
    to: 'team@northwind.test',
    subject: 'Weekly sales report, week 48',
    ago: 180,
    text: 'Hi team,\n\nthe report for week 48 is attached: the raw numbers as CSV, the chart as PNG, and the review meeting as a calendar invite.\n\nRevenue is up 12% on week 47.\n',
    attachments: [
      { type: 'text/csv', filename: 'sales-week-48.csv', body: 'day,orders,revenue\nmon,120,10800\ntue,150,13500\nwed,90,8100\nthu,180,16200\nfri,200,18000\nsat,160,14400\nsun,210,18900\n' },
      { type: 'image/png', filename: 'sales-week-48.png', body: chart },
      {
        type: 'text/calendar',
        filename: 'review.ics',
        body: 'BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Northwind//Reports//EN\r\nBEGIN:VEVENT\r\nUID:review-48@northwind.test\r\nDTSTART:20261202T090000Z\r\nDTEND:20261202T093000Z\r\nSUMMARY:Sales review, week 48\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n',
      },
    ],
  },
  {
    inbox: 'shop',
    from: 'Northwind <news@northwind.test>',
    to: 'priya@example.com',
    subject: 'The winter collection is here',
    ago: 120,
    headers: [
      'List-Unsubscribe: <https://northwind.test/newsletter/unsubscribe?u=8c1e2f>, <mailto:unsubscribe@northwind.test>',
      'List-Id: Northwind news <news.northwind.test>',
    ],
    text: 'The winter collection is here.\n\nWarm layers for cold mornings: https://northwind.test/collections/winter\nLast year\'s sale, still open: https://sale-2025.northwind.invalid/winter\n\nUnsubscribe: https://northwind.test/newsletter/unsubscribe?u=8c1e2f\n',
    html: frame(
      '<img src="cid:logo@northwind.test" width="28" height="28" alt="" style="vertical-align:middle;margin-right:8px;">Northwind',
      `<img src="cid:hero@northwind.test" width="100%" alt="Winter collection" style="display:block;border-radius:8px;margin-bottom:24px;">` +
        h1('The winter collection is here') +
        p('Warm layers for cold mornings, from merino base layers to down jackets.') +
        `<img src="https://images.northwind.test/winter/jackets.jpg" width="100%" alt="Down jackets" style="display:block;border-radius:8px;margin-bottom:16px;">` +
        button('https://northwind.test/collections/winter', 'Shop the collection') +
        p('Missed it last year? <a href="https://sale-2025.northwind.invalid/winter" style="color:#4f46e5;">The 2025 winter sale</a> is still listed.'),
      ' · <a href="https://northwind.test/newsletter/unsubscribe?u=8c1e2f" style="color:#6b7280;">Unsubscribe</a>'
    ),
    related: [
      { type: 'image/png', cid: 'logo@northwind.test', filename: 'logo.png', body: logo },
      { type: 'image/png', cid: 'hero@northwind.test', filename: 'hero.png', body: hero },
    ],
  },
  {
    inbox: 'auth',
    from: 'Northwind <security@northwind.test>',
    to: 'Priya Natarajan <priya@example.com>',
    subject: 'Verify your email address',
    ago: 90,
    text: 'Hi Priya,\n\nconfirm your email address to finish setting up your account:\nhttps://northwind.test/email/verify/3f9a7c2e1b?signature=4b1d\n\nThe link expires in 60 minutes.\n',
    html: frame(
      'Northwind',
      h1('Verify your email address') +
        p('Hi Priya, confirm your email address to finish setting up your account.') +
        button('https://northwind.test/email/verify/3f9a7c2e1b?signature=4b1d', 'Verify email address') +
        p('The link expires in 60 minutes.')
    ),
  },
  {
    inbox: 'auth',
    from: 'Northwind <konto@northwind.test>',
    to: 'Jonas Gruber <jonas@example.at>',
    subject: 'Ihr Anmeldecode für Northwind',
    ago: 45,
    text: 'Hallo Jonas,\n\nIhr Anmeldecode lautet: 731 594\n\nDer Code ist 10 Minuten gültig. Wenn Sie sich nicht anmelden wollten, ignorieren Sie diese E-Mail.\n\nIhr Northwind-Team\n',
    html: frame(
      'Northwind',
      h1('Ihr Anmeldecode') +
        p('Hallo Jonas, mit diesem Code melden Sie sich bei Northwind an. Er ist 10 Minuten gültig.') +
        code('731 594') +
        p('<br>Wenn Sie sich nicht anmelden wollten, ignorieren Sie diese E-Mail.')
    ),
  },
  {
    inbox: 'shop',
    from: 'Northwind <noreply@northwind.test>',
    to: 'Priya Natarajan <priya@example.com>',
    subject: 'Reset your password',
    ago: 20,
    text: 'Hi Priya,\n\nwe got a request to reset the password of your Northwind account.\n\nReset your password: https://northwind.test/password/reset/9d8f7e6a5b4c3d2e1f0a?email=priya%40example.com\n\nThe link expires in 60 minutes. If you did not ask for this, you can ignore this email.\n',
    html: frame(
      'Northwind',
      h1('Reset your password') +
        p('Hi Priya, we got a request to reset the password of your Northwind account.') +
        button('https://northwind.test/password/reset/9d8f7e6a5b4c3d2e1f0a?email=priya%40example.com', 'Reset password') +
        p('The link expires in 60 minutes. If you did not ask for this, you can ignore this email.')
    ),
  },
  {
    inbox: 'auth',
    from: 'Northwind <security@northwind.test>',
    to: 'Priya Natarajan <priya@example.com>',
    subject: 'Your sign-in code',
    ago: 2,
    text: 'Hi Priya,\n\nyour sign-in code is 482913. It expires in 10 minutes.\n\nOn the same device? Sign in with a link instead: https://northwind.test/login/magic/7Qm2xK9aP4vR8sT1?expires=1764337264\n',
    html: frame(
      'Northwind',
      h1('Your sign-in code') +
        p('Hi Priya, use this code to finish signing in to Northwind. It expires in 10 minutes.') +
        code('482913') +
        p('<br>On the same device? <a href="https://northwind.test/login/magic/7Qm2xK9aP4vR8sT1?expires=1764337264" style="color:#4f46e5;">Sign in with a link instead</a>.')
    ),
  },
]

// MIME.

const encoder = new TextEncoder()
const bytes = (body: string | Uint8Array) => (typeof body === 'string' ? encoder.encode(body) : body)
const base64 = (body: string | Uint8Array) => Buffer.from(bytes(body)).toString('base64').replace(/.{76}/g, '$&\r\n')
const encodedWord = (text: string) => (/^[\x20-\x7e]*$/.test(text) ? text : `=?utf-8?B?${Buffer.from(text).toString('base64')}?=`)
const address = (value: string) => value.replace(/^([^<]+?)\s*</, (_, name: string) => `${encodedWord(name)} <`)

let boundaries = 0
const multipart = (subtype: string, parts: string[], extra = '') => {
  const boundary = `=_mailroom_demo_${++boundaries}`
  const body = parts.map((part) => `--${boundary}\r\n${part}`).join('\r\n') + `\r\n--${boundary}--`
  return `Content-Type: multipart/${subtype}; boundary="${boundary}"${extra}\r\n\r\n${body}`
}
const leaf = (part: Part, disposition?: 'inline' | 'attachment') => {
  const headers = [`Content-Type: ${part.type}${part.type.startsWith('text/') ? '; charset=utf-8' : ''}${part.filename ? `; name="${part.filename}"` : ''}`]
  headers.push('Content-Transfer-Encoding: base64')
  if (disposition) headers.push(`Content-Disposition: ${disposition}${part.filename ? `; filename="${part.filename}"` : ''}`)
  if (part.cid) headers.push(`Content-ID: <${part.cid}>`)
  return `${headers.join('\r\n')}\r\n\r\n${base64(part.body)}`
}

function render(mail: Mail, index: number): string {
  const date = new Date(Date.now() - mail.ago * 60_000).toUTCString().replace('GMT', '+0000')
  const head = [
    `From: ${address(mail.from)}`,
    `To: ${address(mail.to)}`,
    `Subject: ${encodedWord(mail.subject)}`,
    `Date: ${date}`,
    `Message-ID: <demo-${index}-${Date.now()}@northwind.test>`,
    'MIME-Version: 1.0',
    ...(mail.headers ?? []),
  ]
  const text = mail.text ? leaf({ type: 'text/plain', body: mail.text }) : null
  let html = mail.html ? leaf({ type: 'text/html', body: mail.html }) : null
  if (html && mail.related?.length) {
    html = multipart('related', [html, ...mail.related.map((part) => leaf(part, 'inline'))])
  }
  const bodies = [text, html].filter((part): part is string => part !== null)
  let body = bodies.length > 1 ? multipart('alternative', bodies) : (bodies[0] ?? '')
  if (mail.attachments?.length) {
    body = multipart('mixed', [body, ...mail.attachments.map((part) => leaf(part, 'attachment'))])
  }
  return `${head.join('\r\n')}\r\n${body}\r\n`
}

// SMTP.

async function send(mail: Mail, raw: string): Promise<void> {
  const socket = connect(Number(smtpPort), smtpHost)
  socket.setEncoding('utf8')
  let buffer = ''
  socket.on('data', (chunk: string) => (buffer += chunk))
  const reply = async (): Promise<string> => {
    for (;;) {
      const line = buffer.split('\r\n').find((entry) => /^\d{3} /.test(entry))
      if (line) {
        buffer = buffer.slice(buffer.indexOf(line) + line.length + 2)
        return line
      }
      await new Promise((resolve) => socket.once('data', resolve))
    }
  }
  const expect = async (code: string, command?: string) => {
    if (command !== undefined) socket.write(`${command}\r\n`)
    const line = await reply()
    if (!line.startsWith(code)) throw new Error(`${mail.subject}: ${command ?? 'greeting'} answered ${line}`)
  }
  await new Promise<void>((resolve, reject) => {
    socket.once('connect', resolve)
    socket.once('error', reject)
  })
  await expect('220')
  await expect('250', 'EHLO demo-seed.local')
  await expect('235', `AUTH PLAIN ${Buffer.from(`\0${mail.inbox}\0demo`).toString('base64')}`)
  await expect('250', `MAIL FROM:<${mail.from.match(/<(.+)>/)?.[1] ?? mail.from}>`)
  await expect('250', `RCPT TO:<${mail.to.match(/<(.+)>/)?.[1] ?? mail.to}>`)
  await expect('354', 'DATA')
  await expect('250', `${raw.replace(/^\./gm, '..')}.`)
  socket.end('QUIT\r\n')
}

for (const [index, mail] of mails.entries()) {
  await send(mail, render(mail, index))
  console.log(`sent to ${mail.inbox}: ${mail.subject}`)
}

// The older mail has been read; the newest of each inbox stays unread.
const read = await fetch(`${http}/api/messages`, {
  method: 'PATCH',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({ q: 'subject:backup OR subject:"order 10042" OR subject:verify', read: true }),
})
console.log(read.ok ? `marked ${(await read.json()).updated} messages read` : `marking read failed: ${read.status}`)
