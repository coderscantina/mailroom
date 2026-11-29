import { connect } from 'node:net'

import { SMTP_PORT } from './servers'

/**
 * Sends one message over a raw SMTP session and returns the reply to its data, or the first
 * reply that refuses a command. `username` logs in first, which picks the inbox.
 */
export async function sendMail(message: string, username?: string): Promise<string> {
  const socket = connect(SMTP_PORT, '127.0.0.1')
  socket.setEncoding('utf8')
  let buffer = ''
  const reply = () =>
    new Promise<string>((resolve) => {
      const check = () => {
        const line = buffer.split('\r\n').find((entry) => /^\d{3} /.test(entry))
        if (!line) return void socket.once('data', (chunk: string) => ((buffer += chunk), check()))
        buffer = buffer.slice(buffer.indexOf(line) + line.length + 2)
        resolve(line)
      }
      check()
    })
  const greeting = await reply()
  if (!greeting.startsWith('220')) {
    socket.destroy()
    return greeting
  }
  const login = username ? [`AUTH PLAIN ${Buffer.from(`\0${username}\0any`).toString('base64')}`] : []
  for (const command of ['EHLO e2e.test', ...login, 'MAIL FROM:<app@e2e.test>', 'RCPT TO:<bob@e2e.test>', 'DATA']) {
    socket.write(`${command}\r\n`)
    const answer = await reply()
    if (/^[45]/.test(answer)) {
      socket.end('QUIT\r\n')
      return answer
    }
  }
  socket.write(`${message.replace(/\r?\n/g, '\r\n')}\r\n.\r\n`)
  const accepted = await reply()
  socket.end('QUIT\r\n')
  return accepted
}

/** A short text message that the `X-Inbox` header routes to `inbox`. */
export const plainMail = (inbox: string, subject: string): string =>
  `X-Inbox: ${inbox}\nFrom: app@e2e.test\nTo: bob@e2e.test\nSubject: ${subject}\n\nHello`
