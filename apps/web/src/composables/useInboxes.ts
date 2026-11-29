import { useQuery } from '@tanstack/vue-query'

import { api } from '~/api/client'
import { queryKeys } from '~/api/query-keys'
import type { InboxList } from '~/generated'
import { queryClient } from '~/plugins/vue-query'

import { useLive } from './useLive'

/** Every inbox with its counts, sorted by name. */
export function useInboxes() {
  return useQuery({ queryKey: queryKeys.inboxes, queryFn: ({ signal }) => api.inboxes(signal) })
}

/** What the server runs: ports, data dir, whether a token is required. */
export function useInfo() {
  return useQuery({ queryKey: queryKeys.info, queryFn: ({ signal }) => api.info(signal) })
}

const reread = () => void queryClient.invalidateQueries({ queryKey: queryKeys.inboxes })

/**
 * Keeps the inbox list live from the `inboxes` topic. Counts patch the cache in place, so a
 * new message updates the sidebar without a request; anything else re-reads the list.
 * Mount once, in the shell.
 */
export function useInboxesLive(): void {
  useLive('inboxes', {
    event: (event) => {
      if (event.name !== 'inbox.counts') return reread()
      const { inbox, total, unread } = event.data
      const list = queryClient.getQueryData<InboxList>(queryKeys.inboxes)
      // A read in flight may predate the change and would overwrite the patch: read again.
      if (queryClient.isFetching({ queryKey: queryKeys.inboxes }) > 0) return reread()
      if (!list?.items.some((item) => item.name === inbox)) return reread()
      queryClient.setQueryData<InboxList>(queryKeys.inboxes, {
        items: list.items.map((item) => (item.name === inbox ? { ...item, total, unread } : item)),
      })
    },
    reset: reread,
  })
}
