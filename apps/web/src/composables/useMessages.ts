import { type InfiniteData, keepPreviousData, useInfiniteQuery, useQuery } from '@tanstack/vue-query'
import { computed, onScopeDispose, toValue, watch, type MaybeRefOrGetter } from 'vue'

import { api, type MessageScope } from '~/api/client'
import { live, type LiveListener } from '~/api/live'
import { queryKeys } from '~/api/query-keys'
import type { MessageDetail, MessageSummary, Page } from '~/generated'
import { queryClient } from '~/plugins/vue-query'

import { useInboxes } from './useInboxes'
import { useLive } from './useLive'

export type ListData = InfiniteData<Page<MessageSummary>, string | null>

/** Topics one stream may carry, less the two the shell and the reader follow. */
const MAX_LIST_TOPICS = 30

/** The browser's IANA zone, sent with every query so `after:today` means the local day. */
export const browserZone = (): string => Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'

/** `inbox:` in a query widens the search past the current inbox (design.md, Layout). */
export const widensScope = (q: string): boolean => /(^|[\s(])-?inbox:/i.test(q)

/**
 * Applies `change` to every cached copy of a message: each list and its detail. `null`
 * removes it from the lists, and each list's total drops with it.
 */
export function updateCachedMessages(change: (message: MessageSummary) => MessageSummary | null): void {
  for (const [key, data] of queryClient.getQueriesData<ListData>({ queryKey: queryKeys.lists })) {
    if (!data) continue
    let removed = 0
    const pages = data.pages.map((page) => {
      const items = page.items.flatMap((item) => {
        const next = change(item)
        if (next === null) removed += 1
        return next === null ? [] : [next]
      })
      return { ...page, items }
    })
    const first = pages[0]
    if (first) pages[0] = { ...first, total: Math.max(0, first.total - removed) }
    queryClient.setQueryData<ListData>(key, { ...data, pages })
  }
  for (const [key, detail] of queryClient.getQueriesData<MessageDetail>({ queryKey: ['message'] })) {
    if (typeof detail !== 'object' || detail === null) continue
    const next = change(detail)
    if (next) queryClient.setQueryData<MessageDetail>(key, { ...detail, ...next })
  }
}

/** Puts a new message at the top of a list, unless the list already holds it. */
export function prependToList(data: ListData, message: MessageSummary): ListData {
  const [first, ...rest] = data.pages
  if (!first || data.pages.some((page) => page.items.some((item) => item.id === message.id))) return data
  return { ...data, pages: [{ ...first, items: [message, ...first.items], total: first.total + 1 }, ...rest] }
}

/** Follows several topics with one listener for the life of the calling scope. */
export function useLiveTopics(topics: MaybeRefOrGetter<string[]>, listener: LiveListener): void {
  let leave: (() => void)[] = []
  const stop = () => {
    leave.forEach((leaveTopic) => leaveTopic())
    leave = []
  }
  watch(
    () => toValue(topics).join(','),
    () => {
      stop()
      leave = toValue(topics).map((topic) => live.follow(topic, listener))
    },
    { immediate: true }
  )
  onScopeDispose(stop)
}

/**
 * One message list, newest first, paged by cursor and kept live. Without a query a new
 * message goes straight to the top from its `message.added` frame; with one the list reads
 * its first page again, since only the server can tell whether the message matches.
 */
export function useMessageList(inbox: MaybeRefOrGetter<string | null>, q: MaybeRefOrGetter<string>) {
  const inboxes = useInboxes()
  const scope = computed<MessageScope>(() => {
    const query = toValue(q).trim()
    return { inbox: widensScope(query) ? null : toValue(inbox), q: query, tz: browserZone() }
  })

  const query = useInfiniteQuery({
    queryKey: computed(() => queryKeys.list(scope.value)),
    queryFn: ({ pageParam, signal }) => api.messages(scope.value, pageParam, signal),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    // The list is kept current by live events, not by refetching.
    staleTime: Infinity,
  })

  const messages = computed(() => query.data.value?.pages.flatMap((page) => page.items) ?? [])
  const total = computed(() => query.data.value?.pages[0]?.total ?? 0)

  const reread = () => void queryClient.invalidateQueries({ queryKey: queryKeys.list(scope.value) })
  let pending: ReturnType<typeof setTimeout> | undefined
  const rereadSoon = () => {
    clearTimeout(pending)
    pending = setTimeout(reread, 150)
  }
  onScopeDispose(() => clearTimeout(pending))

  const topics = computed(() => {
    const own = scope.value.inbox
    if (own) return [`inbox:${own}`]
    return (inboxes.data.value?.items ?? []).slice(0, MAX_LIST_TOPICS).map((item) => `inbox:${item.name}`)
  })

  useLiveTopics(topics, {
    event: (event) => {
      if (event.name === 'message.added') {
        if (scope.value.q) return rereadSoon()
        const data = queryClient.getQueryData<ListData>(queryKeys.list(scope.value))
        if (data) queryClient.setQueryData(queryKeys.list(scope.value), prependToList(data, event.data))
        return
      }
      if (event.name === 'message.deleted' && 'ids' in event.data) {
        const gone = new Set(event.data.ids)
        return updateCachedMessages((message) => (gone.has(message.id) ? null : message))
      }
      reread()
    },
    reset: reread,
  })

  return { query, scope, messages, total }
}

/** One message with its bodies, kept current from its `message:<id>` topic. */
export function useMessage(id: MaybeRefOrGetter<string | null>) {
  const message = useQuery({
    queryKey: computed(() => queryKeys.message(toValue(id) ?? '')),
    queryFn: ({ signal }) => api.message(toValue(id) ?? '', signal),
    enabled: computed(() => toValue(id) !== null),
    // The previous message stays up while the next one loads, so j and k never flash.
    placeholderData: keepPreviousData,
  })
  const reread = () => {
    const current = toValue(id)
    if (current) void queryClient.invalidateQueries({ queryKey: queryKeys.message(current), exact: true })
  }
  useLive(() => (toValue(id) ? `message:${toValue(id)}` : null), { event: reread, reset: reread })
  return message
}

/** The raw message as text, read only when the Source tab opens. */
export function useSource(id: MaybeRefOrGetter<string | null>, enabled: MaybeRefOrGetter<boolean>) {
  return useQuery({
    queryKey: computed(() => queryKeys.source(toValue(id) ?? '')),
    queryFn: ({ signal }) => api.source(toValue(id) ?? '', signal),
    enabled: computed(() => toValue(id) !== null && toValue(enabled)),
    staleTime: Infinity,
  })
}
