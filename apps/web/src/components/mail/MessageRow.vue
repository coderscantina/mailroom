<script setup lang="ts">
// Ported from prototypes/inbox/src/mail/MessageRowA.vue, the settled list rule in
// docs/design.md: the sender leads, then the subject, then a muted snippet. Unread rows carry a
// dot in the gutter, read rows step back in opacity. Milestone 04 renders it in the list.
import RowMarkers from '~/components/mail/RowMarkers.vue'
import { displayName, formatTime } from '~/components/mail/format'
import type { MessageSummary } from '~/generated'
import { useI18n } from '~/plugins/i18n'

defineProps<{ message: MessageSummary; selected: boolean; checkFailed?: boolean }>()

const { locale } = useI18n()
</script>

<template>
  <div class="relative flex flex-col gap-0.5 rounded-control px-4 py-2.5">
    <span
      v-if="!message.read"
      class="absolute top-[1.0625rem] left-[0.3125rem] size-1.5 rounded-full bg-accent-text"
      aria-hidden="true"
    />
    <div
      class="flex flex-col gap-0.5 transition-opacity duration-100 motion-reduce:transition-none"
      :class="message.read && !selected && 'opacity-70'"
    >
      <div class="flex items-baseline gap-3">
        <span
          class="min-w-0 flex-1 truncate"
          :class="!message.read ? 'font-semibold text-primary' : 'font-medium text-foreground'"
        >
          {{ displayName(message.from) }}
        </span>
        <time
          class="shrink-0 tabular-nums"
          :class="!message.read ? 'font-semibold text-primary' : 'text-muted'"
          :datetime="message.received_at"
        >
          {{ formatTime(message.received_at, locale) }}
        </time>
      </div>
      <div class="flex items-center gap-3">
        <span
          class="min-w-0 flex-1 truncate"
          :class="!message.read ? 'font-semibold text-primary' : selected ? 'text-primary' : 'text-foreground'"
        >
          {{ message.subject }}
        </span>
        <RowMarkers
          :message="message"
          :check-failed="checkFailed"
        />
      </div>
      <p class="truncate text-muted">
        {{ message.snippet }}
      </p>
    </div>
  </div>
</template>
