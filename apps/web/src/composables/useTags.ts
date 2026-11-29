import { useQuery } from '@tanstack/vue-query'
import { computed, onScopeDispose, ref, toValue, type MaybeRefOrGetter } from 'vue'

import { api } from '~/api/client'
import { queryKeys } from '~/api/query-keys'
import { tagChange } from '~/components/mail/tags'
import { queryClient } from '~/plugins/vue-query'

import { useInboxes } from './useInboxes'
import { useLive } from './useLive'
import { updateCachedMessages, useLiveTopics } from './useMessages'

/** Inbox topics one stream may carry for the tag list, as the message list follows them. */
const MAX_TAG_TOPICS = 30

const rereadTags = () => void queryClient.invalidateQueries({ queryKey: queryKeys.allTags })

/**
 * Tags with their message counts, of one inbox or of every inbox when `inbox` is null. New
 * and deleted mail changes the inbox counts, and a tag edit updates its messages, so either
 * event reads the list again, a moment later so a burst of mail reads it once.
 */
export function useTags(inbox: MaybeRefOrGetter<string | null>) {
  const inboxes = useInboxes()
  const query = useQuery({
    queryKey: computed(() => queryKeys.tags(toValue(inbox))),
    queryFn: ({ signal }) => api.tags(toValue(inbox), signal),
  })

  let pending: ReturnType<typeof setTimeout> | undefined
  const rereadSoon = () => {
    clearTimeout(pending)
    pending = setTimeout(rereadTags, 250)
  }
  onScopeDispose(() => clearTimeout(pending))

  useLive('inboxes', {
    event: (event) => {
      if (event.name === 'inbox.counts' || event.name === 'inbox.deleted') rereadSoon()
    },
    reset: rereadSoon,
  })
  const topics = computed(() => {
    const own = toValue(inbox)
    if (own) return [`inbox:${own}`]
    return (inboxes.data.value?.items ?? []).slice(0, MAX_TAG_TOPICS).map((item) => `inbox:${item.name}`)
  })
  useLiveTopics(topics, {
    event: (event) => {
      if (event.name === 'message.updated' || event.name === 'inbox.changed') rereadSoon()
    },
    reset: () => {},
  })
  return query
}

/**
 * Adds and removes tags on messages. The server refuses a change that leaves a message with
 * more than 32 tags, and then nothing changes; the error goes to the caller.
 */
export async function editTags(ids: readonly string[], add: string[], remove: string[]): Promise<void> {
  if (ids.length === 0 || (add.length === 0 && remove.length === 0)) return
  await api.patchMessages({ ids: [...ids], add_tags: add, remove_tags: remove })
  const editing = new Set(ids)
  updateCachedMessages((message) => {
    if (!editing.has(message.id)) return message
    const kept = message.tags.filter((tag) => !remove.includes(tag))
    return { ...message, tags: [...kept, ...add.filter((tag) => !kept.includes(tag))] }
  })
  rereadTags()
}

/** The messages the tag editor is open for, with every tag any of them has. */
export interface TagEditing {
  ids: string[]
  tags: string[]
}

const editing = ref<TagEditing | null>(null)

/** The one tag editor, mounted in the inbox view. `t` and the reader and bulk actions open it. */
export function useTagEditor() {
  return {
    editing,
    open: (messages: readonly { id: string; tags: readonly string[] }[]): void => {
      if (messages.length === 0) return
      editing.value = {
        ids: messages.map((message) => message.id),
        tags: [...new Set(messages.flatMap((message) => message.tags))],
      }
    },
    save: async (after: string[]): Promise<void> => {
      const current = editing.value
      if (!current) return
      const { add, remove } = tagChange(current.tags, after)
      await editTags(current.ids, add, remove)
      editing.value = null
    },
  }
}
