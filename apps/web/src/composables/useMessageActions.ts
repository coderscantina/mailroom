import { ref } from 'vue'

import { api } from '~/api/client'
import { queryKeys } from '~/api/query-keys'
import { queryClient } from '~/plugins/vue-query'

import { updateCachedMessages } from './useMessages'

/** Ids one `DELETE /api/messages` takes in its query string (api.md, Limits). */
const DELETE_CHUNK = 100

const resync = () => {
  void queryClient.invalidateQueries({ queryKey: queryKeys.lists })
  void queryClient.invalidateQueries({ queryKey: queryKeys.inboxes })
}

/** Marks messages read or unread. The cache changes first, so the row reacts at once. */
export async function markRead(ids: readonly string[], read: boolean): Promise<void> {
  if (ids.length === 0) return
  const changing = new Set(ids)
  updateCachedMessages((message) => (changing.has(message.id) ? { ...message, read } : message))
  await api.patchMessages({ ids: [...ids], read }).catch(resync)
}

/** Deletes messages, permanently. Their rows leave the lists at once. */
export async function deleteMessages(ids: readonly string[]): Promise<void> {
  if (ids.length === 0) return
  const going = new Set(ids)
  updateCachedMessages((message) => (going.has(message.id) ? null : message))
  for (let start = 0; start < ids.length; start += DELETE_CHUNK) {
    await api.deleteMessages({ ids: ids.slice(start, start + DELETE_CHUNK) }).catch(resync)
  }
}

/** Marks every message of an inbox read, or of every inbox when `inbox` is null. */
export async function markAllRead(inbox: string | null): Promise<void> {
  updateCachedMessages((message) => (inbox === null || message.inbox === inbox ? { ...message, read: true } : message))
  await api.patchMessages({ q: '', ...(inbox ? { inbox } : {}), read: true }).catch(resync)
}

/** Deletes every message of an inbox, or of every inbox when `inbox` is null. */
export async function deleteAll(inbox: string | null): Promise<void> {
  updateCachedMessages((message) => (inbox === null || message.inbox === inbox ? null : message))
  await api.deleteMessages({ q: '', inbox }).catch(resync)
}

/** Deletes an inbox with its settings and mail. */
export async function deleteInbox(inbox: string): Promise<void> {
  updateCachedMessages((message) => (message.inbox === inbox ? null : message))
  await api.deleteInbox(inbox).catch(resync)
}

/** A destructive action waiting for its confirmation dialog. */
export interface PendingConfirm {
  title: string
  description: string
  confirm: string
  run: () => Promise<void> | void
}

const pending = ref<PendingConfirm | null>(null)

/** The one confirmation dialog, mounted in the inbox view. */
export function useConfirm() {
  return {
    pending,
    ask: (request: PendingConfirm): void => {
      pending.value = request
    },
  }
}
