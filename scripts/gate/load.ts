/**
 * The clients the release gate (milestone 11) runs next to the workload, and two probes.
 * Run from the repo root, after `bun install` in apps/web, against a server on SMTP
 * 127.0.0.1:12525 and HTTP 18525 unless --smtp and --http say otherwise:
 *
 *   bun scripts/gate/load.ts --companions --duration 120 &     # then mailroom-workload send
 *   bun scripts/gate/load.ts --companions --probe 1000          # wait latency
 *   bun scripts/gate/load.ts --companions --queries 200         # list and search over HTTP
 *
 * --companions keeps the clients the milestone names connected: a headless Chromium on the
 * load-0 inbox with its live event stream, two MCP sessions (one over streamable HTTP, one
 * through `mailroom mcp`) and ten concurrent waits that stay held. They stop after
 * --duration seconds or on ctrl-c, else once the probes and queries are done.
 * --probe N times N rounds from SMTP acknowledgement to wait response in inbox `probe`,
 * starting --probe-after seconds in. --queries N runs each list and search query of
 * `mailroom-workload query` N times over HTTP.
 */
import { spawn } from 'node:child_process'
import { createRequire } from 'node:module'
import { connect, type Socket } from 'node:net'
import { createInterface } from 'node:readline'
import { parseArgs } from 'node:util'

const { values: args } = parseArgs({
  options: {
    http: { type: 'string', default: 'http://127.0.0.1:18525' },
    smtp: { type: 'string', default: '127.0.0.1:12525' },
    bin: { type: 'string', default: 'target/release/mailroom' },
    web: { type: 'string', default: 'apps/web' },
    companions: { type: 'boolean', default: false },
    probe: { type: 'string', default: '0' },
    'probe-size': { type: 'string', default: '1k' },
    queries: { type: 'string', default: '0' },
    duration: { type: 'string', default: '0' },
    inbox: { type: 'string', default: 'load-0' },
    'probe-after': { type: 'string', default: '0' },
  },
})
const HTTP = args.http!
const [SMTP_HOST, SMTP_PORT] = args.smtp!.split(':')
const now = () => performance.now()
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

function percentile(values: number[], p: number): number {
  if (values.length === 0) return 0
  const sorted = [...values].sort((a, b) => a - b)
  return sorted[Math.min(sorted.length, Math.max(1, Math.ceil((p / 100) * sorted.length))) - 1]!
}
const summary = (values: number[]) =>
  `n ${values.length}, p50 ${percentile(values, 50).toFixed(2)} ms, p95 ${percentile(values, 95).toFixed(2)} ms, ` +
  `p99 ${percentile(values, 99).toFixed(2)} ms, max ${percentile(values, 100).toFixed(2)} ms`

let stopping = false

// --- Ten concurrent waits. Five wait for a code in sign-in mail, which workload mail never
// carries, five for one of 5,000 recipients, so they stay held and check every burst.
type Counter = { ok: number; timeout: number; error: number }
const waitCounters: Counter = { ok: 0, timeout: 0, error: 0 }
async function waiter(index: number): Promise<void> {
  const inbox = `load-${index % 4}`
  const q = index < 5 ? 'subject:"sign-in code"' : `to:user${index * 997}@example.test`
  while (!stopping) {
    const params = new URLSearchParams({ inbox, q, timeout: '10s', extract: index < 5 ? 'code' : 'none' })
    try {
      const response = await fetch(`${HTTP}/api/wait?${params}`)
      await response.arrayBuffer()
      if (response.status === 200) waitCounters.ok++
      else if (response.status === 408) waitCounters.timeout++
      else waitCounters.error++
    } catch {
      waitCounters.error++
      await sleep(100)
    }
  }
}

// --- MCP: a tool loop an agent would run, over HTTP or through the stdio bridge.
type Mcp = { call: (method: string, params: unknown) => Promise<{ result?: { isError?: boolean }; error?: unknown }>; close: () => void }
const mcpCounters = { http: { calls: 0, toolErrors: 0, failures: 0 }, stdio: { calls: 0, toolErrors: 0, failures: 0 } }

function httpMcp(): Mcp {
  let id = 0
  let version: string | undefined
  return {
    async call(method, params) {
      const headers: Record<string, string> = { 'content-type': 'application/json', accept: 'application/json, text/event-stream' }
      if (version) headers['mcp-protocol-version'] = version
      const response = await fetch(`${HTTP}/mcp`, { method: 'POST', headers, body: JSON.stringify({ jsonrpc: '2.0', id: ++id, method, params }) })
      const answer = (await response.json()) as { result?: { protocolVersion?: string; isError?: boolean } }
      if (method === 'initialize') version = answer.result?.protocolVersion
      return answer
    },
    close() {},
  }
}

function stdioMcp(): Mcp {
  const child = spawn(args.bin!, ['mcp', '--url', HTTP], { stdio: ['pipe', 'pipe', 'inherit'] })
  const pending = new Map<number, (answer: never) => void>()
  createInterface({ input: child.stdout! }).on('line', (line) => {
    const answer = JSON.parse(line) as { id?: number }
    if (answer.id !== undefined) pending.get(answer.id)?.(answer as never)
    pending.delete(answer.id!)
  })
  let id = 0
  return {
    call(method, params) {
      const own = ++id
      return new Promise((resolve) => {
        pending.set(own, resolve)
        child.stdin!.write(`${JSON.stringify({ jsonrpc: '2.0', id: own, method, params })}\n`)
      })
    },
    close() {
      child.stdin!.end()
      child.kill('SIGTERM')
    },
  }
}

async function agent(kind: 'http' | 'stdio', inbox: string): Promise<void> {
  const counters = mcpCounters[kind]
  const mcp = kind === 'http' ? httpMcp() : stdioMcp()
  await mcp.call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: `gate-${kind}`, version: '1' } })
  const tool = async (name: string, toolArgs: Record<string, unknown>) => {
    counters.calls++
    try {
      const answer = await mcp.call('tools/call', { name, arguments: toolArgs })
      if (answer.error) counters.failures++
      else if (answer.result?.isError) counters.toolErrors++
    } catch {
      counters.failures++
    }
  }
  while (!stopping) {
    await tool('wait_for_message', { inbox, timeout_seconds: 10, extract: 'code' })
    await tool('get_message', { id: 'latest', inbox, max_chars: 4000 })
    await tool('get_code', { id: 'latest', inbox })
    await tool('search_messages', { query: 'password', inbox, limit: 10 })
  }
  mcp.close()
}

// --- A headless browser on the inbox, with its live event stream.
const browserState = { sse: 0, sseStatus: [] as number[], consoleErrors: 0 }
async function browser(inbox: string): Promise<() => Promise<void>> {
  const requireFromWeb = createRequire(`${process.cwd()}/${args.web}/package.json`)
  const { chromium } = requireFromWeb('@playwright/test') as typeof import('@playwright/test')
  const instance = await chromium.launch()
  const page = await instance.newPage()
  page.on('response', (response) => {
    if (response.url().includes('/api/events')) {
      browserState.sse++
      browserState.sseStatus.push(response.status())
    }
  })
  page.on('console', (message) => {
    if (message.type() === 'error') browserState.consoleErrors++
  })
  await page.goto(`${HTTP}/inboxes/${inbox}`)
  await page.waitForLoadState('networkidle').catch(() => {})
  return async () => {
    await instance.close()
  }
}

// --- One SMTP session that sends a message and resolves on its acknowledgement.
class Smtp {
  private buffer = ''
  private waiting: ((line: string) => void) | undefined
  private constructor(private socket: Socket) {
    socket.setNoDelay(true)
    socket.on('data', (chunk) => {
      this.buffer += chunk.toString('latin1')
      this.drain()
    })
  }
  private drain() {
    // A reply ends with a line whose fourth character is a space.
    const match = /(^|\r\n)(\d{3}) [^\r\n]*\r\n/.exec(this.buffer)
    if (match && this.waiting) {
      const end = match.index + match[0].length
      const reply = this.buffer.slice(0, end)
      this.buffer = this.buffer.slice(end)
      const resolve = this.waiting
      this.waiting = undefined
      resolve(reply)
    }
  }
  private reply(): Promise<string> {
    return new Promise((resolve) => {
      this.waiting = resolve
      this.drain()
    })
  }
  async command(line: string): Promise<string> {
    const reply = this.reply()
    this.socket.write(`${line}\r\n`)
    return reply
  }
  static async open(username: string): Promise<Smtp> {
    const socket = connect(Number(SMTP_PORT), SMTP_HOST)
    await new Promise((resolve) => socket.once('connect', resolve))
    const smtp = new Smtp(socket)
    await smtp.reply()
    await smtp.command('EHLO gate.example')
    await smtp.command(`AUTH PLAIN ${Buffer.from(`\0${username}\0x`).toString('base64')}`)
    return smtp
  }
  /** Sends one message and returns the time its 250 arrived. */
  async send(raw: string): Promise<number> {
    await this.command('MAIL FROM:<probe@gate.example>')
    await this.command('RCPT TO:<dev@gate.example>')
    await this.command('DATA')
    const reply = this.reply()
    this.socket.write(`${raw}\r\n.\r\n`)
    const answer = await reply
    const at = now()
    if (!answer.startsWith('250')) throw new Error(`not accepted: ${answer}`)
    return at
  }
  close() {
    this.socket.end('QUIT\r\n')
  }
}

function probeMessage(round: number, size: number): string {
  const code = String(100000 + round).slice(-6)
  const filler = 'Thanks for signing in to the gate shop. '.repeat(Math.max(0, Math.floor(size / 40)))
  const lines = filler.match(/.{1,76}(\s|$)/g) ?? []
  return [
    'From: Gate <probe@gate.example>',
    'To: Dev <dev@gate.example>',
    `Subject: Your sign-in code ${round}`,
    `Message-ID: <${round}.${Date.now()}@gate.example>`,
    'MIME-Version: 1.0',
    'Content-Type: text/html; charset=utf-8',
    '',
    `<p>Your code is <b>${code}</b>.</p>`,
    ...lines.map((line) => `<p>${line.trim()}</p>`),
  ].join('\r\n')
}

async function probe(rounds: number): Promise<void> {
  const size = args['probe-size']!.endsWith('k') ? Number(args['probe-size']!.slice(0, -1)) * 1024 : Number(args['probe-size'])
  const smtp = await Smtp.open('probe')
  const latencies: number[] = []
  let early = 0
  let wrong = 0
  let since = 'now'
  for (let round = 1; round <= rounds; round++) {
    const params = new URLSearchParams({ inbox: 'probe', since, extract: 'code', timeout: '10s' })
    let answeredAt = 0
    const answer = fetch(`${HTTP}/api/wait?${params}`).then(async (response) => {
      const body = (await response.json()) as { code?: string; messages: { id: string }[] }
      answeredAt = now()
      return body
    })
    await sleep(5)
    const ackedAt = await smtp.send(probeMessage(round, size))
    const body = await answer
    if (body.code !== String(100000 + round).slice(-6)) wrong++
    if (answeredAt < ackedAt) early++
    latencies.push(answeredAt - ackedAt)
    since = body.messages[0]!.id
  }
  smtp.close()
  console.log(`wait probe, ${args['probe-size']} HTML with a code: ${summary(latencies)}; answered before its ack ${early}, wrong code ${wrong}`)
}

// --- The list and search queries of `mailroom-workload query`, over HTTP.
async function queries(runs: number): Promise<void> {
  const inboxes = ((await (await fetch(`${HTTP}/api/inboxes`)).json()) as { items: { name: string; total: number }[] }).items
  const largest = inboxes.reduce((a, b) => (b.total > a.total ? b : a))
  const total = inboxes.reduce((sum, inbox) => sum + inbox.total, 0)
  console.log(`${total} messages in ${inboxes.length} inboxes, the largest is ${largest.name} with ${largest.total}`)
  const L = largest.name
  const table: [string, string | null, string][] = [
    ['inbox list, first page', L, ''],
    ['all mail, first page', null, ''],
    ['common word', null, 'ka'],
    ['common word in inbox', L, 'ka'],
    ['rare word', null, '4242'],
    ['two words', null, 'password tolen'],
    ['phrase', null, '"reset your password"'],
    ['prefix', null, 'shami*'],
    ['subject field in inbox', L, 'subject:weekly'],
    ['from field', null, `from:${L}`],
    ['to field', null, 'to:user42'],
    ['word or word', null, 'invoice OR welcome'],
    ['word without word', L, 'password -reset'],
    ['unread with attachment', L, 'is:unread has:attachment'],
    ['last 7 days', null, 'after:7d'],
    ['word in the last day', null, 'ka after:1d'],
    ['larger than', null, 'larger:49k'],
    ['tag', null, 'tag:checkout'],
    ['header', null, 'header:X-Mailer=mailroom'],
    ['message id', null, 'message-id:nobody@nowhere.example'],
  ]
  const all: number[] = []
  let worst = { p95: 0, label: '' }
  console.log(`${'query'.padEnd(28)} ${'p50 ms'.padStart(9)} ${'p95 ms'.padStart(9)} ${'max ms'.padStart(9)}  total`)
  for (const [label, inbox, q] of table) {
    const latencies: number[] = []
    let before: string | null = null
    let matched = 0
    for (let run = 0; run < runs; run++) {
      const params = new URLSearchParams({ q, limit: '50' })
      if (before) params.set('before', before)
      const path = inbox ? `/api/inboxes/${inbox}/messages` : '/api/messages'
      const started = now()
      const response = await fetch(`${HTTP}${path}?${params}`)
      const page = (await response.json()) as { total: number; next_cursor?: string | null }
      latencies.push(now() - started)
      if (!response.ok) throw new Error(`${label}: ${response.status} ${JSON.stringify(page)}`)
      matched = page.total
      before = run % 4 === 3 ? null : (page.next_cursor ?? null)
    }
    const p95 = percentile(latencies, 95)
    console.log(
      `${label.padEnd(28)} ${percentile(latencies, 50).toFixed(2).padStart(9)} ${p95.toFixed(2).padStart(9)} ${percentile(latencies, 100).toFixed(2).padStart(9)}  ${matched}`,
    )
    if (p95 > worst.p95) worst = { p95, label }
    all.push(...latencies)
  }
  console.log(`all ${all.length} requests over HTTP: ${summary(all)}; worst query p95 ${worst.p95.toFixed(2)} ms (${worst.label})`)
}

// --- Run.
const tasks: Promise<void>[] = []
let closeBrowser: (() => Promise<void>) | undefined
if (args.companions) {
  closeBrowser = await browser(args.inbox!)
  for (let index = 0; index < 10; index++) tasks.push(waiter(index))
  tasks.push(agent('http', 'load-1'), agent('stdio', 'load-2'))
  await sleep(1000)
  console.log(`companions up: browser on ${args.inbox} with ${browserState.sse} event stream(s) ${JSON.stringify(browserState.sseStatus)}, 2 MCP sessions, 10 waits`)
}
const stop = new Promise<void>((resolve) => process.once('SIGINT', () => resolve()))
if (Number(args.probe) > 0) {
  await sleep(Number(args['probe-after']) * 1000)
  await probe(Number(args.probe))
}
if (Number(args.queries) > 0) await queries(Number(args.queries))
if (Number(args.duration) > 0) await Promise.race([sleep(Number(args.duration) * 1000), stop])
if (args.companions) {
  stopping = true
  console.log(
    `companions: waits ${JSON.stringify(waitCounters)}, MCP http ${JSON.stringify(mcpCounters.http)}, MCP stdio ${JSON.stringify(mcpCounters.stdio)}, ` +
      `browser event streams ${browserState.sse} ${JSON.stringify(browserState.sseStatus)}, console errors ${browserState.consoleErrors}`,
  )
  await closeBrowser?.()
  // Waits and MCP calls still held end with their timeouts; do not wait for them.
  process.exit(0)
}
