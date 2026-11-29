import type { MessageScope } from './client'

/** Vue Query keys start with the resource path. */
export const queryKeys = {
  info: ['info'] as const,
  inboxes: ['inboxes'] as const,
  /** Every message list; a scope narrows it to one. */
  lists: ['messages'] as const,
  list: (scope: MessageScope) => ['messages', scope.inbox, scope.q] as const,
  message: (id: string) => ['message', id] as const,
  source: (id: string) => ['message', id, 'source'] as const,
  /** Every tag list; an inbox, or null for every inbox, narrows it to one. */
  allTags: ['tags'] as const,
  tags: (inbox: string | null) => ['tags', inbox] as const,
  rules: (inbox: string) => ['rules', inbox] as const,
}
