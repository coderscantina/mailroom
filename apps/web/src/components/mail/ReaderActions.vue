<script setup lang="ts">
// Ported from prototypes/inbox/src/mail/ReaderActions.vue. Release is disabled while no relay
// is configured. The read action flips with the message's flag.
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '~/components/ui/tooltip'
import { type MessageKey, useI18n } from '~/plugins/i18n'

const props = defineProps<{ canRelease: boolean; read: boolean }>()
const emit = defineEmits<{ read: []; tags: []; release: []; raw: []; delete: [] }>()

type Action = 'read' | 'tags' | 'release' | 'raw' | 'delete'

const { t } = useI18n()

const actions = computed<{ id: Action; icon: string; label: MessageKey; key?: string }[]>(() => [
  props.read
    ? { id: 'read', icon: 'lucide:mail', label: 'inbox.markUnread', key: 'U' }
    : { id: 'read', icon: 'lucide:mail-open', label: 'inbox.markRead', key: 'U' },
  { id: 'tags', icon: 'lucide:tag', label: 'tags.edit', key: 'T' },
  { id: 'release', icon: 'lucide:forward', label: 'reader.release' },
  { id: 'raw', icon: 'lucide:file-code-2', label: 'reader.raw' },
  { id: 'delete', icon: 'lucide:trash-2', label: 'reader.delete', key: 'E' },
])

const fire = (id: Action) => {
  if (id === 'read') emit('read')
  else if (id === 'tags') emit('tags')
  else if (id === 'release') emit('release')
  else if (id === 'raw') emit('raw')
  else emit('delete')
}
</script>

<template>
  <TooltipProvider :delay-duration="300">
    <div class="flex shrink-0 items-center gap-0.5">
      <Tooltip
        v-for="action in actions"
        :key="action.id"
      >
        <TooltipTrigger as-child>
          <Button
            :disabled="action.id === 'release' && !canRelease"
            variant="ghost"
            size="icon"
            class="text-muted hover:text-primary"
            :aria-label="t(action.label)"
            :data-demo="`reader-${action.id}`"
            @click="fire(action.id)"
          >
            <Icon :name="action.icon" />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="bottom">
          {{ t(action.label) }}
          <kbd
            v-if="action.key"
            class="ml-1.5 rounded-sm bg-fill-strong px-1 text-2xs"
          >{{ action.key }}</kbd>
        </TooltipContent>
      </Tooltip>
    </div>
  </TooltipProvider>
</template>
