<script setup lang="ts">
// The actions for the messages picked in the list, above the rows while any are picked.
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import { useI18n } from '~/plugins/i18n'

defineProps<{ count: number }>()
const emit = defineEmits<{ read: []; unread: []; tags: []; delete: []; clear: [] }>()

const { t } = useI18n()
</script>

<template>
  <div
    data-demo="bulk-bar"
    role="toolbar"
    :aria-label="t('inbox.bulkActions')"
    class="mx-3 mb-2 flex shrink-0 items-center gap-1 rounded-control bg-fill py-1 pr-1 pl-3"
  >
    <span
      class="mr-auto font-medium whitespace-nowrap text-primary tabular-nums"
      aria-live="polite"
    >{{ t('inbox.selected', { count }) }}</span>
    <Button
      variant="ghost"
      size="sm"
      @click="emit('read')"
    >
      <Icon name="lucide:mail-open" />
      <span class="@max-[30rem]:sr-only">{{ t('inbox.markRead') }}</span>
    </Button>
    <Button
      variant="ghost"
      size="sm"
      @click="emit('unread')"
    >
      <Icon name="lucide:mail" />
      <span class="@max-[30rem]:sr-only">{{ t('inbox.markUnread') }}</span>
    </Button>
    <Button
      variant="ghost"
      size="sm"
      data-demo="bulk-tags"
      @click="emit('tags')"
    >
      <Icon name="lucide:tag" />
      <span class="@max-[30rem]:sr-only">{{ t('tags.edit') }}</span>
    </Button>
    <Button
      variant="ghost"
      size="sm"
      @click="emit('delete')"
    >
      <Icon name="lucide:trash-2" />
      <span class="@max-[30rem]:sr-only">{{ t('reader.delete') }}</span>
    </Button>
    <Button
      variant="ghost"
      size="icon"
      class="text-muted"
      :aria-label="t('inbox.clearSelection')"
      @click="emit('clear')"
    >
      <Icon name="lucide:x" />
    </Button>
  </div>
</template>
