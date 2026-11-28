<script setup lang="ts">
// After Holocron's AppSidebar and AppSidebarNav: brand, jump field, grouped rows, a quiet footer.
import Icon from '~/components/Icon.vue'
import { tags } from '~/mail/data'
import { useMailbox } from '~/mail/useMailbox'
import SidebarRow from '~/shell/SidebarRow.vue'

const mailbox = useMailbox()
const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)
</script>

<template>
  <div class="flex h-full min-h-0 flex-col select-none">
    <div class="flex h-shell-header shrink-0 items-center px-4">
      <span class="flex h-8 min-w-0 items-center gap-2 px-2.5 text-sm font-semibold text-sidebar-accent-foreground">
        <span class="grid size-5 shrink-0 place-items-center rounded-[5px] bg-primary text-primary-foreground">
          <Icon
            name="lucide:inbox"
            size="13"
            aria-hidden="true"
          />
        </span>
        Mailroom
      </span>
    </div>

    <div class="shrink-0 px-4 pt-2 pb-2">
      <button
        type="button"
        class="flex h-shell-nav w-full cursor-pointer items-center gap-3 rounded-control bg-fill pr-2 pl-3 text-sm text-muted transition-colors duration-150 ease-butter hover:bg-fill-strong"
        :aria-keyshortcuts="isMac ? 'Meta+K' : 'Control+K'"
      >
        <Icon
          name="lucide:search"
          size="16"
          class="shrink-0"
          aria-hidden="true"
        />
        <span class="truncate">Jump to anything</span>
        <kbd class="ml-auto shrink-0 rounded-sm bg-fill-strong px-1.5 py-0.5 text-2xs">{{ isMac ? '⌘K' : 'Ctrl K' }}</kbd>
      </button>
    </div>

    <nav
      class="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-4 pt-4 pb-4"
      aria-label="Mailboxes"
    >
      <div class="flex flex-col gap-shell-gap">
        <h2 class="truncate px-2.5 pb-1.5 text-[0.8125rem] leading-5 text-muted">Inboxes</h2>
        <SidebarRow
          label="All inboxes"
          icon="lucide:inbox"
          :active="mailbox.activeInbox.value === null && mailbox.activeTag.value === null"
          :unread="mailbox.unreadIn(() => true)"
          @select="mailbox.showInbox(null)"
        />
        <SidebarRow
          v-for="inbox in mailbox.inboxes"
          :key="inbox.name"
          :label="inbox.name"
          icon="lucide:folder"
          :active="mailbox.activeInbox.value === inbox.name"
          :unread="mailbox.unreadIn((message) => message.inbox === inbox.name)"
          :attention="inbox.chaos ? 'Chaos on: RCPT TO answers 451 for 20% of sessions' : undefined"
          @select="mailbox.showInbox(inbox.name)"
        />
      </div>

      <div class="flex flex-col gap-shell-gap">
        <h2 class="truncate px-2.5 pb-1.5 text-[0.8125rem] leading-5 text-muted">Tags</h2>
        <SidebarRow
          v-for="tag in tags"
          :key="tag"
          :label="tag"
          icon="lucide:hash"
          :active="mailbox.activeTag.value === tag"
          :unread="mailbox.unreadIn((message) => message.tags.includes(tag))"
          @select="mailbox.showTag(tag)"
        />
      </div>
    </nav>

    <div class="shrink-0 px-4 pb-4">
      <p class="flex items-center gap-2 px-2.5 text-sm text-sidebar-muted">
        <Icon
          name="lucide:radio-tower"
          size="16"
          class="shrink-0 opacity-75"
          aria-hidden="true"
        />
        <span class="truncate">SMTP on <span class="tabular-nums select-text">127.0.0.1:1025</span></span>
      </p>
    </div>
  </div>
</template>
