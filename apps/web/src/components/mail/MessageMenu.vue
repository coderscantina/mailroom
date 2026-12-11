<script setup lang="ts">
// The right-click menu of a list row. It acts on the picked messages when the row is one of
// them, else on the row alone, as a mail client does. The keys it shows act on the open
// message or the picked ones.
import Icon from '~/components/Icon.vue'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuShortcut,
  ContextMenuTrigger,
} from '~/components/ui/context-menu'
import type { MessageSummary } from '~/generated'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ targets: MessageSummary[]; picked: boolean }>()
const emit = defineEmits<{ read: [read: boolean]; tags: []; pick: []; raw: []; delete: [] }>()

const { t } = useI18n()
const allRead = computed(() => props.targets.every((message) => message.read))
</script>

<template>
  <ContextMenu>
    <ContextMenuTrigger as-child>
      <slot />
    </ContextMenuTrigger>
    <ContextMenuContent data-demo="row-menu">
      <p
        v-if="targets.length > 1"
        class="px-2 py-1.5 text-xs text-muted tabular-nums"
      >
        {{ t('inbox.selected', { count: targets.length }) }}
      </p>
      <ContextMenuItem @select="emit('read', !allRead)">
        <Icon :name="allRead ? 'lucide:mail' : 'lucide:mail-open'" />
        {{ allRead ? t('inbox.markUnread') : t('inbox.markRead') }}
        <ContextMenuShortcut>U</ContextMenuShortcut>
      </ContextMenuItem>
      <ContextMenuItem @select="emit('tags')">
        <Icon name="lucide:tag" />
        {{ t('tags.edit') }}
        <ContextMenuShortcut>T</ContextMenuShortcut>
      </ContextMenuItem>
      <ContextMenuItem @select="emit('pick')">
        <Icon :name="picked ? 'lucide:square-minus' : 'lucide:square-check'" />
        {{ picked ? t('inbox.unpick') : t('inbox.pick') }}
        <ContextMenuShortcut>X</ContextMenuShortcut>
      </ContextMenuItem>
      <ContextMenuItem
        v-if="targets.length === 1"
        @select="emit('raw')"
      >
        <Icon name="lucide:file-code-2" />
        {{ t('reader.raw') }}
      </ContextMenuItem>
      <ContextMenuSeparator />
      <ContextMenuItem @select="emit('delete')">
        <Icon name="lucide:trash-2" />
        {{ t('reader.delete') }}
        <ContextMenuShortcut>E</ContextMenuShortcut>
      </ContextMenuItem>
    </ContextMenuContent>
  </ContextMenu>
</template>
