<script setup lang="ts">
// Adapted from Kit (f447e797, MIT) via Holocron's CommandPalette.vue (b606ff3): jump to an
// inbox, plus the shell's actions. `g i` opens it with the inboxes only.
import Icon from '~/components/Icon.vue'
import {
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandShortcut,
} from '~/components/ui/command'
import { DialogDescription, DialogTitle } from '~/components/ui/dialog'
import { signOut } from '~/composables/useAccess'
import { useColorMode } from '~/composables/useColorMode'
import { useCommandPalette } from '~/composables/useCommandPalette'
import { useInboxActions } from '~/composables/useInboxActions'
import { useInboxes, useInfo } from '~/composables/useInboxes'
import { useShortcut, useShortcutHelp } from '~/composables/useShortcuts'
import { useI18n } from '~/plugins/i18n'

const { t, locale, setLocale } = useI18n()
const router = useRouter()
const palette = useCommandPalette()
const { isDark, setMode } = useColorMode()
const shortcutHelp = useShortcutHelp()
const inboxes = useInboxes()
const info = useInfo()
const route = useRoute()
const currentInbox = computed(() => (typeof route.params.inbox === 'string' ? route.params.inbox : null))
const inboxActions = useInboxActions(currentInbox)

interface Action {
  id: string
  label: string
  icon: string
  shortcut?: string
  run: () => void
}

const actions = computed<Action[]>(() => [
  { id: 'mark-all-read', label: t('inbox.markAllRead'), icon: 'lucide:mail-check', run: inboxActions.markAllRead },
  { id: 'delete-all', label: t('inbox.deleteAll'), icon: 'lucide:trash-2', run: inboxActions.deleteAll },
  ...(currentInbox.value
    ? [
        { id: 'inbox-settings', label: t('settings.open'), icon: 'lucide:settings', run: inboxActions.openSettings },
        { id: 'delete-inbox', label: t('inbox.deleteInbox'), icon: 'lucide:folder-x', run: inboxActions.deleteInbox },
      ]
    : []),
  {
    id: 'theme',
    label: isDark.value ? t('commandPalette.lightMode') : t('commandPalette.darkMode'),
    icon: isDark.value ? 'lucide:sun' : 'lucide:moon',
    run: () => setMode(isDark.value ? 'light' : 'dark'),
  },
  {
    id: 'language',
    label: t('commandPalette.otherLanguage'),
    icon: 'lucide:languages',
    run: () => setLocale(locale.value === 'en' ? 'de' : 'en'),
  },
  { id: 'shortcuts', label: t('shortcuts.title'), icon: 'lucide:keyboard', shortcut: '?', run: () => shortcutHelp.show() },
  ...(info.data.value?.token_required
    ? [{ id: 'sign-out', label: t('auth.signOut'), icon: 'lucide:log-out', run: () => void signOut() }]
    : []),
])

useShortcut({
  keys: 'mod+k',
  description: () => t('commandPalette.open'),
  allowInInput: true,
  allowInOverlay: true,
  handler: () => palette.toggle(),
})

useShortcut({
  keys: 'g i',
  description: () => t('shortcuts.jumpToInbox'),
  handler: () => palette.open('inboxes'),
})

const run = (action: () => void) => {
  palette.close()
  action()
}
</script>

<template>
  <CommandDialog v-model:open="palette.isOpen.value">
    <DialogTitle class="sr-only">{{ t('commandPalette.title') }}</DialogTitle>
    <DialogDescription class="sr-only">{{ t('commandPalette.description') }}</DialogDescription>
    <CommandInput
      :placeholder="palette.mode.value === 'inboxes' ? t('commandPalette.inboxPlaceholder') : t('commandPalette.placeholder')"
    />
    <CommandList
      data-demo="palette"
      :aria-label="t('commandPalette.results')"
    >
      <CommandEmpty>{{ t('commandPalette.empty') }}</CommandEmpty>
      <CommandGroup :heading="t('shell.inboxes')">
        <CommandItem
          value="all-inboxes"
          @select="run(() => router.push({ name: 'all' }))"
        >
          <Icon name="lucide:inbox" />
          {{ t('shell.allInboxes') }}
        </CommandItem>
        <CommandItem
          v-for="inbox in inboxes.data.value?.items ?? []"
          :key="inbox.name"
          :value="`inbox:${inbox.name}`"
          @select="run(() => router.push({ name: 'inbox', params: { inbox: inbox.name } }))"
        >
          <Icon name="lucide:folder" />
          <span class="min-w-0 flex-1 truncate">{{ inbox.name }}</span>
          <CommandShortcut v-if="inbox.unread">{{ inbox.unread }}</CommandShortcut>
        </CommandItem>
      </CommandGroup>
      <CommandGroup
        v-if="palette.mode.value === 'all'"
        :heading="t('commandPalette.actions')"
      >
        <CommandItem
          v-for="action in actions"
          :key="action.id"
          :value="action.label"
          @select="run(action.run)"
        >
          <Icon :name="action.icon" />
          {{ action.label }}
          <CommandShortcut v-if="action.shortcut">{{ action.shortcut }}</CommandShortcut>
        </CommandItem>
      </CommandGroup>
    </CommandList>
  </CommandDialog>
</template>
