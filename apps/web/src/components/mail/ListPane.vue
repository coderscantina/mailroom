<script setup lang="ts">
// Ported from prototypes/inbox/src/mail/ListPane.vue: the search field above the list, in scope
// for the current inbox. Milestone 04 fills the list; until then it says how to send mail here.
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import { EmptyState } from '~/components/ui/empty-state'
import { useInboxes, useInfo } from '~/composables/useInboxes'
import { useShell } from '~/composables/useShell'
import { useShortcut } from '~/composables/useShortcuts'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ inbox: string | null }>()

const { t } = useI18n()
const shell = useShell()
const inboxes = useInboxes()
const info = useInfo()
const search = ref<HTMLInputElement | null>(null)
const query = ref('')

const scope = computed(() => props.inbox ?? t('inbox.allScope'))
const smtp = computed(() => info.data.value?.smtp.addr ?? '127.0.0.1:1025')
const total = computed(() => {
  const items = inboxes.data.value?.items ?? []
  const shown = props.inbox ? items.filter((item) => item.name === props.inbox) : items
  return shown.reduce((sum, item) => sum + item.total, 0)
})

useShortcut({
  keys: '/',
  description: () => t('shortcuts.search'),
  handler: () => search.value?.focus(),
})
useShortcut({ keys: 'escape', description: () => t('shortcuts.clearSearch'), handler: null })

const leave = () => {
  query.value = ''
  search.value?.blur()
}
</script>

<template>
  <section
    data-demo="list"
    :aria-label="t('inbox.messages')"
    class="@container flex min-h-0 min-w-0 flex-col select-none"
  >
    <h1 class="sr-only">{{ inbox ?? t('shell.allInboxes') }}</h1>
    <div class="flex h-16 shrink-0 items-center gap-2 px-3">
      <Button
        variant="ghost"
        size="icon"
        class="text-muted lg:hidden"
        data-demo="open-drawer"
        :aria-label="t('shell.openMailboxes')"
        @click="shell.drawerOpen.value = true"
      >
        <Icon name="lucide:menu" />
      </Button>
      <label class="flex h-shell-control min-w-0 flex-1 items-center gap-2.5 rounded-control bg-fill px-3 text-sm text-muted focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-ring">
        <Icon
          name="lucide:search"
          size="16"
          class="shrink-0"
          aria-hidden="true"
        />
        <span class="sr-only">{{ t('inbox.searchLabel') }}</span>
        <input
          ref="search"
          v-model="query"
          type="search"
          data-demo="search"
          :placeholder="t('inbox.search', { scope })"
          class="min-w-0 flex-1 bg-transparent text-primary outline-none placeholder:text-muted"
          @keydown.escape.prevent="leave"
        >
        <kbd class="shrink-0 rounded-sm bg-fill-strong px-1.5 py-0.5 text-2xs">/</kbd>
      </label>
    </div>

    <div class="flex min-h-0 flex-1 flex-col overflow-y-auto px-3 pb-3 scrollbar-thin">
      <EmptyState
        v-if="total === 0"
        data-demo="list-empty"
        icon="lucide:inbox"
        class="my-auto border-0"
        :title="inbox ? t('inbox.emptyOne', { inbox }) : t('inbox.emptyAll')"
        :description="inbox ? t('inbox.emptyOneHint', { smtp, inbox }) : t('inbox.emptyAllHint', { smtp })"
      />
      <EmptyState
        v-else
        data-demo="list-empty"
        icon="lucide:mails"
        class="my-auto border-0"
        :title="t('inbox.count', { count: total, scope }, total)"
      />
    </div>
  </section>
</template>
