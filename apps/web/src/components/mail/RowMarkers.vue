<script setup lang="ts">
// Ported from prototypes/inbox/src/mail/RowMarkers.vue. Icons for what a message carries;
// only a failed check takes color.
import Icon from '~/components/Icon.vue'
import type { MessageSummary } from '~/generated'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{
  message: MessageSummary
  /** The HTML or link check failed. The summary does not say; the list passes it in. */
  checkFailed?: boolean
}>()

const { t } = useI18n()

const markers = computed(() => {
  const list: { icon: string; label: string; warn?: boolean }[] = []
  if (props.checkFailed) list.push({ icon: 'lucide:triangle-alert', label: t('mail.checkFailed'), warn: true })
  if (props.message.attachment_count) list.push({ icon: 'lucide:paperclip', label: t('mail.attachment') })
  if (props.message.code_count) list.push({ icon: 'lucide:key-round', label: t('mail.code') })
  if (props.message.link_count) list.push({ icon: 'lucide:link', label: t('mail.link') })
  return list
})
</script>

<template>
  <span class="flex shrink-0 items-center gap-1.5">
    <Icon
      v-for="marker in markers"
      :key="marker.icon"
      :name="marker.icon"
      size="14"
      :class="marker.warn ? 'text-warning' : 'text-muted'"
      :aria-label="marker.label"
      role="img"
    />
  </span>
</template>
