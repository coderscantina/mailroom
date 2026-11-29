import { computed, toValue, type MaybeRefOrGetter } from 'vue'
import { useRouter } from 'vue-router'

import { useI18n } from '~/plugins/i18n'

import { useInboxes } from './useInboxes'
import { deleteAll, deleteInbox, markAllRead, useConfirm } from './useMessageActions'

/**
 * Mark all read, delete all, open the settings and delete the inbox, for an inbox or for
 * every inbox when it is null. The deletes ask first. The list menu and the command palette
 * share these.
 */
export function useInboxActions(inbox: MaybeRefOrGetter<string | null>) {
  const { t } = useI18n()
  const router = useRouter()
  const inboxes = useInboxes()
  const { ask } = useConfirm()

  const counts = computed(() => {
    const name = toValue(inbox)
    const items = (inboxes.data.value?.items ?? []).filter((item) => name === null || item.name === name)
    return {
      total: items.reduce((sum, item) => sum + item.total, 0),
      unread: items.reduce((sum, item) => sum + item.unread, 0),
    }
  })
  const scope = computed(() => toValue(inbox) ?? t('inbox.allScope'))

  return {
    counts,
    markAllRead: () => void markAllRead(toValue(inbox)),
    deleteAll: () =>
      ask({
        title: t('inbox.confirmDeleteAll', { scope: scope.value }),
        description: t('inbox.confirmDeleteAllHint', { count: counts.value.total }, counts.value.total),
        confirm: t('inbox.deleteAll'),
        run: () => deleteAll(toValue(inbox)),
      }),
    openSettings: () => {
      const name = toValue(inbox)
      if (name) void router.push({ name: 'inbox-settings', params: { inbox: name } })
    },
    deleteInbox: () => {
      const name = toValue(inbox)
      if (!name) return
      ask({
        title: t('inbox.confirmDeleteInbox', { inbox: name }),
        description: t('inbox.confirmDeleteInboxHint', { inbox: name, count: counts.value.total }, counts.value.total),
        confirm: t('inbox.deleteInbox'),
        run: async () => {
          await router.push({ name: 'all' })
          await deleteInbox(name)
        },
      })
    },
  }
}
