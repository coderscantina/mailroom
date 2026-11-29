<script setup lang="ts">
// Ported from prototypes/inbox/src/shell/MailSidebar.vue, after Holocron's AppSidebar and
// AppSidebarNav: brand, jump field, the inbox rows with live unread counts, a quiet footer.
import Icon from '~/components/Icon.vue'
import AppearanceMenu from '~/components/shell/AppearanceMenu.vue'
import SidebarRow from '~/components/shell/SidebarRow.vue'
import SidebarTags from '~/components/shell/SidebarTags.vue'
import { Button } from '~/components/ui/button'
import { useCommandPalette } from '~/composables/useCommandPalette'
import { useInboxes, useInfo } from '~/composables/useInboxes'
import { IS_MAC } from '~/lib/shortcuts'
import { useI18n } from '~/plugins/i18n'

const emit = defineEmits<{ navigate: [] }>()

const { t } = useI18n()
const route = useRoute()
const palette = useCommandPalette()
const inboxes = useInboxes()
const info = useInfo()

const items = computed(() => inboxes.data.value?.items ?? [])
const totalUnread = computed(() => items.value.reduce((sum, inbox) => sum + inbox.unread, 0))
const activeInbox = computed(() => (typeof route.params.inbox === 'string' ? route.params.inbox : null))

/** The palette hands focus back to whatever held it when it opened, so the trigger takes it first. */
const openPalette = (event: MouseEvent) => {
  if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus()
  palette.open()
  emit('navigate')
}
</script>

<template>
  <div class="flex h-full min-h-0 flex-col select-none">
    <div class="flex h-shell-header shrink-0 items-center px-4">
      <RouterLink
        :to="{ name: 'all' }"
        class="flex h-8 min-w-0 items-center gap-2 rounded-md px-2.5 text-sm font-semibold text-sidebar-accent-foreground transition-colors duration-200 ease-butter hover:bg-sidebar-accent"
        @click="emit('navigate')"
      >
        <span class="grid size-5 shrink-0 place-items-center rounded-[5px] bg-primary text-primary-foreground">
          <Icon
            name="lucide:inbox"
            size="13"
            aria-hidden="true"
          />
        </span>
        Mailroom
      </RouterLink>
    </div>

    <div class="shrink-0 px-4 pt-2 pb-2">
      <button
        type="button"
        data-demo="jump"
        class="flex h-shell-nav w-full cursor-pointer items-center gap-3 rounded-control bg-fill pr-2 pl-3 text-sm text-muted transition-colors duration-150 ease-butter hover:bg-fill-strong focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
        :aria-keyshortcuts="IS_MAC ? 'Meta+K' : 'Control+K'"
        @click="openPalette"
      >
        <Icon
          name="lucide:search"
          size="16"
          class="shrink-0"
          aria-hidden="true"
        />
        <span class="truncate">{{ t('commandPalette.jump') }}</span>
        <kbd class="ml-auto shrink-0 rounded-sm bg-fill-strong px-1.5 py-0.5 text-2xs">{{ IS_MAC ? '⌘K' : 'Ctrl K' }}</kbd>
      </button>
    </div>

    <nav
      class="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-4 pt-4 pb-4"
      :aria-label="t('shell.mailboxes')"
    >
      <div class="flex flex-col gap-shell-gap">
        <h2 class="truncate px-2.5 pb-1.5 text-[0.8125rem] leading-5 text-muted">{{ t('shell.inboxes') }}</h2>
        <SidebarRow
          :label="t('shell.allInboxes')"
          icon="lucide:inbox"
          :to="{ name: 'all' }"
          :active="activeInbox === null"
          :unread="totalUnread"
          @navigate="emit('navigate')"
        />
        <SidebarRow
          v-for="inbox in items"
          :key="inbox.name"
          :label="inbox.name"
          icon="lucide:folder"
          :to="{ name: 'inbox', params: { inbox: inbox.name } }"
          :active="activeInbox === inbox.name"
          :unread="inbox.unread"
          :attention="inbox.chaos ? t('shell.chaosOn') : undefined"
          :data-inbox="inbox.name"
          @navigate="emit('navigate')"
        />
        <div
          v-if="inboxes.isError.value"
          class="flex items-center gap-2 px-3 py-2 text-muted"
          role="status"
        >
          <span class="min-w-0 flex-1">{{ t('shell.inboxesFailed') }}</span>
          <Button
            variant="ghost"
            size="sm"
            @click="inboxes.refetch()"
          >
            {{ t('actions.retry') }}
          </Button>
        </div>
      </div>
      <SidebarTags
        :inbox="activeInbox"
        @navigate="emit('navigate')"
      />
    </nav>

    <div class="flex shrink-0 items-center gap-2 pr-3 pb-3 pl-4">
      <p class="flex min-w-0 flex-1 items-center gap-2 px-2.5 text-sm text-sidebar-muted">
        <Icon
          name="lucide:radio-tower"
          size="16"
          class="shrink-0 opacity-75"
          aria-hidden="true"
        />
        <span
          v-if="info.data.value"
          class="truncate"
          :title="t('shell.smtpListening', { addr: info.data.value.smtp.addr })"
        >SMTP <span class="tabular-nums select-text">{{ info.data.value.smtp.addr }}</span></span>
      </p>
      <AppearanceMenu />
    </div>
  </div>
</template>
