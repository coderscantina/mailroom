/**
 * The journeys' servers. Ports stay clear of a running Mailroom or Mailpit on 1025 and 8025.
 * `MAILROOM_E2E_PORT_OFFSET` shifts all four, so checkouts can run their journeys side by side.
 */
const offset = Number(process.env.MAILROOM_E2E_PORT_OFFSET ?? 0)

export const OPEN_PORT = 8131 + offset
export const TOKEN_PORT = 8132 + offset
export const SMTP_PORT = 1131 + offset
export const TOKEN_SMTP_PORT = 1132 + offset
export const OPEN_URL = `http://127.0.0.1:${OPEN_PORT}`
export const TOKEN_URL = `http://127.0.0.1:${TOKEN_PORT}`
export const E2E_TOKEN = 'e2e-token-0123456789'
