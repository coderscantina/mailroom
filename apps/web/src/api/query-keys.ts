import type { MessageScope } from './client'

/** Vue Query keys start with the resource path. */
export const queryKeys = {
  info: ['info'] as const,
  inboxes: ['inboxes'] as const,
  /** One inbox with its settings. */
  inbox: (name: string) => ['inbox', name] as const,
  /** Every message list; a scope narrows it to one. */
  lists: ['messages'] as const,
  list: (scope: MessageScope) => ['messages', scope.inbox, scope.q] as const,
  message: (id: string) => ['message', id] as const,
  source: (id: string) => ['message', id, 'source'] as const,
}
