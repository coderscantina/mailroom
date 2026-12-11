<script setup lang="ts">
// Ported from prototypes/inbox/src/mail/MessageRowA.vue, the settled list rule in
// docs/design.md: the sender leads, then the subject, then a muted snippet. Unread rows carry a
// dot in the gutter, read rows step back in opacity. The step back dims the sender and the
// subject, in primary ink, to 70%: the time and snippet are muted already, and dimmed they
// would fall below WCAG AA contrast. A row picked for a bulk action shows a check instead.
import Icon from '~/components/Icon.vue'
import RowMarkers from '~/components/mail/RowMarkers.vue'
import { displayName, formatTime } from '~/components/mail/format'
import type { MessageSummary } from '~/generated'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ message: MessageSummary; selected: boolean; checked?: boolean; checkFailed?: boolean }>()

const { t, dateLocale } = useI18n()
const dim = computed(() => [
  'transition-opacity duration-100 motion-reduce:transition-none',
  props.message.read && !props.selected && 'opacity-70',
])
</script>

<template>
  <div class="relative flex flex-col gap-0.5 rounded-control px-4 py-2.5">
    <Icon
      v-if="checked"
      name="lucide:check"
      size="12"
      class="absolute top-[0.875rem] left-[0.125rem] text-primary"
      aria-hidden="true"
    />
    <span
      v-else-if="!message.read"
      class="absolute top-[1.0625rem] left-[0.3125rem] size-1.5 rounded-full bg-accent-text"
      aria-hidden="true"
    />
    <div class="flex flex-col gap-0.5">
      <div class="flex items-baseline gap-3">
        <span
          class="min-w-0 flex-1 truncate"
          :class="[!message.read ? 'font-semibold text-primary' : 'font-medium text-primary', dim]"
        >
          {{ displayName(message.from) }}
        </span>
        <time
          class="shrink-0 tabular-nums"
          :class="!message.read ? 'font-semibold text-primary' : 'text-muted'"
          :datetime="message.received_at"
        >
          {{ formatTime(message.received_at, dateLocale) }}
        </time>
      </div>
      <div class="flex items-center gap-3">
        <span
          class="min-w-0 flex-1 truncate"
          :class="[!message.read ? 'font-semibold text-primary' : 'text-primary', dim]"
        >
          {{ message.subject || t('mail.noSubject') }}
        </span>
        <RowMarkers
          :message="message"
          :check-failed="checkFailed"
        />
      </div>
      <p class="truncate text-muted">
        {{ message.snippet }}
      </p>
      <span
        v-if="checked"
        class="sr-only"
      >{{ t('inbox.picked') }}</span>
      <span
        v-if="!message.read"
        class="sr-only"
      >{{ t('inbox.unread') }}</span>
    </div>
  </div>
</template>
