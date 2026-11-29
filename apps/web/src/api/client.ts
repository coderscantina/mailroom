import type {
  Deleted,
  ErrorBody,
  ErrorCode,
  HtmlCheck,
  Info,
  Inbox,
  InboxList,
  LinkCheckList,
  InboxPatch,
  MessageDetail,
  MessagesPatch,
  MessageSummary,
  Page,
  Release,
  ReleaseRequest,
  RuleList,
  SessionRequest,
  TagList,
  Updated,
} from '~/generated'
import { errorCodes } from '~/generated'

/** A proxy's HTML error page can be arbitrarily large; keep enough to identify it. */
const MAX_ERROR_TEXT = 500

/** Every non-2xx answer. Screens branch on `code`, never on `message`. */
export class ApiError extends Error {
  readonly status: number
  readonly body: ErrorBody

  constructor(status: number, body: ErrorBody) {
    super(body.error.message)
    this.name = 'ApiError'
    this.status = status
    this.body = body
  }

  get code(): ErrorCode {
    return this.body.error.code
  }
}

/** The request never got an answer: offline, refused, aborted. */
export class NetworkError extends Error {
  constructor(cause: unknown) {
    super('Network request failed', { cause })
    this.name = 'NetworkError'
  }
}

const isErrorCode = (value: unknown): value is ErrorCode => errorCodes.some((code) => code === value)

/** A code for answers that are not ours, such as a proxy page. */
const codeForStatus = (status: number): ErrorCode =>
  status === 401 ? 'unauthorized' : status === 404 ? 'not_found' : status === 413 ? 'payload_too_large' : 'internal'

async function errorBody(response: Response): Promise<ErrorBody> {
  const text = await response.text().catch(() => '')
  try {
    const parsed: unknown = JSON.parse(text)
    if (typeof parsed === 'object' && parsed !== null && 'error' in parsed) {
      const { error } = parsed as Partial<ErrorBody>
      if (error && isErrorCode(error.code)) return { error }
    }
  } catch {
    // Not JSON: fall through to the status-based body.
  }
  const message = text.slice(0, MAX_ERROR_TEXT) || response.statusText || `HTTP ${response.status}`
  return { error: { code: codeForStatus(response.status), message, details: null } }
}

/** Messages one list request asks for. */
export const PAGE_SIZE = 50

/** What a list shows: an inbox or every inbox, narrowed by a query in the search language. */
export interface MessageScope {
  inbox: string | null
  q: string
  /** The browser's zone, for dates in `q`. */
  tz: string
}

/** A path under one message, such as its sandboxed HTML or a part. */
export function messageUrl(id: string, path: 'raw' | 'html' | `parts/${string}`, params: Record<string, string> = {}): string {
  const query = new URLSearchParams(params).toString()
  return `/api/messages/${encodeURIComponent(id)}/${path}${query ? `?${query}` : ''}`
}

/** One server-sent event: its `id`, `event` name and `data`. */
export interface SseFrame {
  id: string | null
  event: string
  data: string
}

/**
 * Splits a server-sent event stream into frames. Lines of one `data` are joined with
 * newlines; comments and `retry` are ignored. Returns the unfinished tail for the next chunk.
 */
export function parseFrames(buffer: string, onFrame: (frame: SseFrame) => void): string {
  const blocks = buffer.split(/\r?\n\r?\n/)
  const rest = blocks.pop() ?? ''
  for (const block of blocks) {
    const frame: SseFrame = { id: null, event: 'message', data: '' }
    const data: string[] = []
    for (const line of block.split(/\r?\n/)) {
      const colon = line.indexOf(':')
      if (colon === 0) continue
      const field = colon < 0 ? line : line.slice(0, colon)
      const value = colon < 0 ? '' : line.slice(colon + (line[colon + 1] === ' ' ? 2 : 1))
      if (field === 'id') frame.id = value
      else if (field === 'event') frame.event = value
      else if (field === 'data') data.push(value)
    }
    if (data.length > 0) onFrame({ ...frame, data: data.join('\n') })
  }
  return rest
}

export interface StreamHandlers {
  /** The server accepted the stream. */
  open: () => void
  frame: (frame: SseFrame) => void
  /** The stream ended: the server closed it, the network dropped, or the request failed. */
  end: (error: ApiError | NetworkError | null) => void
}

type Fetch = (input: string, init: RequestInit) => Promise<Response>

/**
 * The one transport. Views and composables call its typed methods and never `fetch`. The
 * session cookie rides along on same-origin requests.
 */
export class ApiClient {
  private unauthorized: (() => void) | null = null

  constructor(private readonly send: Fetch = (input, init) => fetch(input, init)) {}

  /** Called when any request answers 401, so the UI can ask for the token. */
  onUnauthorized(handler: () => void): void {
    this.unauthorized = handler
  }

  private async request(path: string, init: RequestInit = {}): Promise<Response> {
    let response: Response
    try {
      response = await this.send(path, { credentials: 'same-origin', ...init })
    } catch (error) {
      throw new NetworkError(error)
    }
    if (!response.ok) {
      const error = new ApiError(response.status, await errorBody(response))
      if (error.code === 'unauthorized') this.unauthorized?.()
      throw error
    }
    return response
  }

  private async json<T>(path: string, init?: RequestInit): Promise<T> {
    const response = await this.request(path, init)
    // The server is the types' source: both come from crates/api.
    return (await response.json()) as T
  }

  info(signal?: AbortSignal): Promise<Info> {
    return this.json('/api/info', { signal })
  }

  inboxes(signal?: AbortSignal): Promise<InboxList> {
    return this.json('/api/inboxes', { signal })
  }

  /** A page of messages, newest first: one inbox, or every inbox when `inbox` is null. */
  messages(scope: MessageScope, before: string | null, signal?: AbortSignal): Promise<Page<MessageSummary>> {
    const params = new URLSearchParams({ q: scope.q, tz: scope.tz, limit: String(PAGE_SIZE) })
    if (before) params.set('before', before)
    const base = scope.inbox ? `/api/inboxes/${encodeURIComponent(scope.inbox)}/messages` : '/api/messages'
    return this.json(`${base}?${params}`, { signal })
  }

  message(id: string, signal?: AbortSignal): Promise<MessageDetail> {
    return this.json(`/api/messages/${encodeURIComponent(id)}`, { signal })
  }

  /** The stored bytes as text, for the Source tab. */
  async source(id: string, signal?: AbortSignal): Promise<string> {
    const response = await this.request(messageUrl(id, 'raw'), { signal })
    return response.text()
  }

  /** The HTML check, computed on the server from the message alone. */
  htmlCheck(id: string, signal?: AbortSignal): Promise<HtmlCheck> {
    return this.json(`/api/messages/${encodeURIComponent(id)}/html-check`, { signal })
  }

  /** The last link check. Reading it sends no request to the links. */
  linkCheck(id: string, signal?: AbortSignal): Promise<LinkCheckList> {
    return this.json(`/api/messages/${encodeURIComponent(id)}/link-check`, { signal })
  }

  /**
   * Runs the link check now: the server requests the links of the message. Verify, reset and
   * magic links are skipped unless `includeOneTime`, because a request can use them up.
   */
  runLinkCheck(id: string, includeOneTime = false): Promise<LinkCheckList> {
    const query = includeOneTime ? '?include_one_time=true' : ''
    return this.json(`/api/messages/${encodeURIComponent(id)}/link-check${query}`, { method: 'POST' })
  }

  patchMessages(body: MessagesPatch): Promise<Updated> {
    return this.json('/api/messages', {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    })
  }

  /** Deletes by ids, or by query with an optional inbox. An empty query clears the scope. */
  deleteMessages(selection: { ids: readonly string[] } | { q: string; inbox: string | null }): Promise<Deleted> {
    const params = new URLSearchParams()
    if ('ids' in selection) params.set('ids', selection.ids.join(','))
    else {
      params.set('q', selection.q)
      if (selection.inbox) params.set('inbox', selection.inbox)
    }
    return this.json(`/api/messages?${params}`, { method: 'DELETE' })
  }

  /** Tags with message counts: one inbox's, or every inbox's when `inbox` is null. */
  tags(inbox: string | null, signal?: AbortSignal): Promise<TagList> {
    const query = inbox ? `?${new URLSearchParams({ inbox })}` : ''
    return this.json(`/api/tags${query}`, { signal })
  }

  rules(inbox: string, signal?: AbortSignal): Promise<RuleList> {
    return this.json(`/api/inboxes/${encodeURIComponent(inbox)}/rules`, { signal })
  }

  /** Replaces the inbox's rules as a whole. The answer has the tags normalized. */
  putRules(inbox: string, body: RuleList): Promise<RuleList> {
    return this.json(`/api/inboxes/${encodeURIComponent(inbox)}/rules`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    })
  }

  release(id: string, body: ReleaseRequest): Promise<Release> {
    return this.json(`/api/messages/${encodeURIComponent(id)}/release`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    })
  }

  /** One inbox with its settings. */
  inbox(inbox: string, signal?: AbortSignal): Promise<Inbox> {
    return this.json(`/api/inboxes/${encodeURIComponent(inbox)}`, { signal })
  }

  /** Replaces the settings the patch holds and returns the inbox. */
  patchInbox(inbox: string, body: InboxPatch): Promise<Inbox> {
    return this.json(`/api/inboxes/${encodeURIComponent(inbox)}`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    })
  }

  async deleteInbox(inbox: string): Promise<void> {
    await this.request(`/api/inboxes/${encodeURIComponent(inbox)}`, { method: 'DELETE' })
  }

  async signIn(body: SessionRequest): Promise<void> {
    await this.request('/api/session', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    })
  }

  async signOut(): Promise<void> {
    await this.request('/api/session', { method: 'DELETE' })
  }

  /**
   * Opens `GET /api/events` for `topics`, resuming after `lastEventId` when given. Returns
   * the close function; closing never calls `end`.
   */
  events(topics: readonly string[], lastEventId: string | null, handlers: StreamHandlers): () => void {
    const controller = new AbortController()
    const headers: Record<string, string> = { Accept: 'text/event-stream' }
    if (lastEventId) headers['Last-Event-ID'] = lastEventId
    const path = `/api/events?topics=${encodeURIComponent(topics.join(','))}`

    const run = async () => {
      const response = await this.request(path, { headers, signal: controller.signal })
      handlers.open()
      const reader = response.body?.pipeThrough(new TextDecoderStream()).getReader()
      let buffer = ''
      while (reader) {
        const { done, value } = await reader.read()
        if (done) break
        buffer = parseFrames(buffer + value, handlers.frame)
      }
    }
    run().then(
      () => controller.signal.aborted || handlers.end(null),
      (error: unknown) => {
        if (controller.signal.aborted) return
        handlers.end(error instanceof ApiError ? error : new NetworkError(error))
      }
    )
    return () => controller.abort()
  }
}

/** The application's single transport. */
export const api = new ApiClient()
