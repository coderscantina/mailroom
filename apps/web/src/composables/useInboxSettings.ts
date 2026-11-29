import { useMutation, useQuery } from '@tanstack/vue-query'
import { toValue, type MaybeRefOrGetter } from 'vue'

import { api } from '~/api/client'
import { queryKeys } from '~/api/query-keys'
import type { InboxPatch } from '~/generated'
import { queryClient } from '~/plugins/vue-query'

import { useLive } from './useLive'

/** One inbox with its settings, re-read when another client changes or deletes it. */
export function useInboxSettings(inbox: MaybeRefOrGetter<string>) {
  const reread = () => void queryClient.invalidateQueries({ queryKey: queryKeys.inbox(toValue(inbox)) })
  useLive('inboxes', {
    event: (event) => {
      if ((event.name === 'inbox.updated' || event.name === 'inbox.deleted') && event.data.inbox === toValue(inbox)) reread()
    },
    reset: reread,
  })
  return useQuery({
    queryKey: () => queryKeys.inbox(toValue(inbox)),
    queryFn: ({ signal }) => api.inbox(toValue(inbox), signal),
  })
}

/** Stores a settings patch. The sidebar re-reads, so the chaos marker follows. */
export function useSaveInboxSettings(inbox: MaybeRefOrGetter<string>) {
  return useMutation({
    mutationFn: (patch: InboxPatch) => api.patchInbox(toValue(inbox), patch),
    onSuccess: (updated) => {
      queryClient.setQueryData(queryKeys.inbox(updated.name), updated)
      void queryClient.invalidateQueries({ queryKey: queryKeys.inboxes })
    },
  })
}
