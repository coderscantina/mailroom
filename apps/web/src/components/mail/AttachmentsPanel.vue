<script setup lang="ts">
// Every part that is not a body, with a download and a preview for images.
import { messageUrl } from '~/api/client'
import Icon from '~/components/Icon.vue'
import { formatBytes } from '~/components/mail/format'
import type { Attachment, MessageDetail } from '~/generated'
import { useI18n } from '~/plugins/i18n'

defineProps<{ message: MessageDetail }>()

const { t } = useI18n()

const PREVIEWABLE = /^image\/(png|jpeg|gif|webp|avif|bmp|svg\+xml)$/

const icon = (attachment: Attachment): string => {
  const type = attachment.content_type
  if (type.startsWith('image/')) return 'lucide:image'
  if (type === 'application/pdf') return 'lucide:file-text'
  if (type === 'text/calendar') return 'lucide:calendar'
  if (type === 'message/rfc822') return 'lucide:mail'
  if (type.startsWith('text/')) return 'lucide:file-text'
  return 'lucide:file'
}

const name = (attachment: Attachment): string => attachment.filename ?? t('reader.unnamedPart', { part: attachment.part })
</script>

<template>
  <ul data-demo="attachments">
    <li
      v-for="attachment in message.attachments"
      :key="attachment.part"
      class="flex items-center gap-3 border-b border-divider px-5 py-3 max-sm:flex-wrap max-sm:px-4"
    >
      <img
        v-if="PREVIEWABLE.test(attachment.content_type)"
        :src="messageUrl(message.id, `parts/${attachment.part}`)"
        :alt="t('reader.preview', { name: name(attachment) })"
        class="size-12 shrink-0 rounded-md border border-hairline bg-white object-contain"
        loading="lazy"
      >
      <span
        v-else
        class="grid size-12 shrink-0 place-items-center rounded-md bg-fill text-muted"
      >
        <Icon
          :name="icon(attachment)"
          size="20"
          aria-hidden="true"
        />
      </span>
      <span class="flex min-w-0 flex-1 flex-col">
        <span class="truncate text-primary select-text">{{ name(attachment) }}</span>
        <span class="truncate text-muted">
          {{ attachment.content_type }} · {{ formatBytes(attachment.size) }}<template v-if="attachment.inline"> · {{ t('reader.inline') }}</template>
        </span>
      </span>
      <a
        :href="messageUrl(message.id, `parts/${attachment.part}`, { download: '1' })"
        class="flex h-8 shrink-0 items-center gap-1.5 rounded-control bg-fill px-2.5 text-primary transition-colors duration-100 hover:bg-fill-strong focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
        :aria-label="t('reader.downloadNamed', { name: name(attachment) })"
      >
        <Icon
          name="lucide:download"
          size="15"
          class="text-muted"
          aria-hidden="true"
        />
        {{ t('reader.download') }}
      </a>
    </li>
  </ul>
</template>
