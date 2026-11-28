<script setup lang="ts">
// A mail client row: the sender leads, then the subject, then a muted snippet.
// Unread rows carry a dot in the gutter, read rows step back in opacity.
import { displayName, formatTime } from '~/mail/format'
import RowMarkers from '~/mail/RowMarkers.vue'
import type { Message } from '~/mail/types'

defineProps<{ message: Message; selected: boolean }>()
</script>

<template>
  <div class="relative flex flex-col gap-0.5 rounded-control px-4 py-2.5">
    <span
      v-if="message.unread"
      class="absolute top-[1.0625rem] left-[0.3125rem] size-1.5 rounded-full bg-accent-text"
      aria-hidden="true"
    />
    <div
      class="flex flex-col gap-0.5 transition-opacity duration-100 motion-reduce:transition-none"
      :class="!message.unread && !selected && 'opacity-70'"
    >
    <div class="flex items-baseline gap-3">
      <span
        class="min-w-0 flex-1 truncate"
        :class="message.unread ? 'font-semibold text-primary' : 'font-medium text-foreground'"
      >
        {{ displayName(message.from) }}
      </span>
      <time
        class="shrink-0 tabular-nums"
        :class="message.unread ? 'font-semibold text-primary' : 'text-muted'"
        :datetime="message.receivedAt"
      >
        {{ formatTime(message.receivedAt) }}
      </time>
    </div>
    <div class="flex items-center gap-3">
      <span
        class="min-w-0 flex-1 truncate"
        :class="message.unread ? 'font-semibold text-primary' : selected ? 'text-primary' : 'text-foreground'"
      >
        {{ message.subject }}
      </span>
      <RowMarkers :message="message" />
    </div>
    <p class="truncate text-muted">
      {{ message.snippet }}
    </p>
    </div>
  </div>
</template>
