<script setup lang="ts">
import Icon from '~/components/Icon.vue'
import { checkFailed, primaryCode, primaryLink, type Message } from '~/mail/types'

/** Icons for what a message carries. Only a failed check takes color. */
const props = defineProps<{ message: Message }>()

const markers = computed(() => {
  const list: { icon: string; label: string; warn?: boolean }[] = []
  if (checkFailed(props.message)) list.push({ icon: 'lucide:triangle-alert', label: 'Check failed', warn: true })
  if (props.message.attachments.length) list.push({ icon: 'lucide:paperclip', label: 'Attachment' })
  if (primaryCode(props.message)) list.push({ icon: 'lucide:key-round', label: 'Code' })
  const link = primaryLink(props.message)
  if (link) list.push({ icon: 'lucide:link', label: `${link.kind} link` })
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
