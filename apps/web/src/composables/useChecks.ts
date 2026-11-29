import { useMutation, useQuery } from '@tanstack/vue-query'
import { computed, toValue, type MaybeRefOrGetter } from 'vue'

import { api } from '~/api/client'
import { queryKeys } from '~/api/query-keys'
import type { LinkCheckList } from '~/generated'
import { queryClient } from '~/plugins/vue-query'

import { useLive } from './useLive'

/** The HTML check of a message with an HTML body. It never changes, so it is read once. */
export function useHtmlCheck(id: MaybeRefOrGetter<string | null>, hasHtml: MaybeRefOrGetter<boolean>) {
  return useQuery({
    queryKey: computed(() => queryKeys.htmlCheck(toValue(id) ?? '')),
    queryFn: ({ signal }) => api.htmlCheck(toValue(id) ?? '', signal),
    enabled: computed(() => toValue(id) !== null && toValue(hasHtml)),
    staleTime: Infinity,
  })
}

/**
 * The last link check of a message, kept current from `message.link_checked`. Reading it
 * sends nothing to the links; only {@link useRunLinkCheck} does.
 */
export function useLinkCheck(id: MaybeRefOrGetter<string | null>, hasLinks: MaybeRefOrGetter<boolean>) {
  const query = useQuery({
    queryKey: computed(() => queryKeys.linkCheck(toValue(id) ?? '')),
    queryFn: ({ signal }) => api.linkCheck(toValue(id) ?? '', signal),
    enabled: computed(() => toValue(id) !== null && toValue(hasLinks)),
    staleTime: Infinity,
  })
  const reread = () => {
    const current = toValue(id)
    if (current) void queryClient.invalidateQueries({ queryKey: queryKeys.linkCheck(current) })
  }
  useLive(() => (toValue(id) && toValue(hasLinks) ? `message:${toValue(id)}` : null), {
    event: (event) => {
      if (event.name === 'message.link_checked') reread()
    },
    reset: reread,
  })
  return query
}

/** Starts the link check of a message. Only a click calls this. */
export function useRunLinkCheck() {
  return useMutation({
    mutationFn: ({ id, includeOneTime }: { id: string; includeOneTime?: boolean }) => api.runLinkCheck(id, includeOneTime),
    onSuccess: (list: LinkCheckList, { id }) => queryClient.setQueryData(queryKeys.linkCheck(id), list),
  })
}
