<script setup lang="ts">
// Ported from prototypes/inbox/src/mail/ReaderHeader.vue, the settled reader header rule in
// docs/design.md: subject and actions, From and To in a label grid with the time, inbox and
// tags on the right, then the copy controls. The subject is an h2: the list pane holds the
// page's h1.
import Icon from '~/components/Icon.vue'
import ReaderActions from '~/components/mail/ReaderActions.vue'
import ReaderFactsRow from '~/components/mail/ReaderFacts.vue'
import { hasFacts, type ReaderFacts } from '~/components/mail/facts'
import { formatWhen } from '~/components/mail/format'
import type { MessageSummary } from '~/generated'
import { useI18n } from '~/plugins/i18n'

defineProps<{ message: MessageSummary; facts: ReaderFacts; now: Date; canRelease: boolean }>()
defineEmits<{ read: []; tags: []; release: []; raw: []; delete: [] }>()

const { t, dateLocale } = useI18n()
const words = computed(() => ({ today: t('mail.today'), yesterday: t('mail.yesterday') }))
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="flex items-start gap-4">
      <h2 class="min-w-0 flex-1 pt-0.5 text-xl font-semibold text-primary select-text">
        {{ message.subject || t('mail.noSubject') }}
      </h2>
      <ReaderActions
        :can-release="canRelease"
        :read="message.read"
        @read="$emit('read')"
        @tags="$emit('tags')"
        @release="$emit('release')"
        @raw="$emit('raw')"
        @delete="$emit('delete')"
      />
    </div>

    <div class="grid grid-cols-[3rem_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-1.5">
      <span class="text-muted">{{ t('reader.from') }}</span>
      <span class="truncate select-text">
        <span class="font-medium text-primary">{{ message.from?.name ?? message.from?.address }}</span>
        <span
          v-if="message.from?.name"
          class="text-muted"
        > &lt;{{ message.from.address }}&gt;</span>
      </span>
      <time
        class="text-right text-muted tabular-nums"
        :datetime="message.received_at"
      >{{ formatWhen(message.received_at, now, dateLocale, words) }}</time>

      <span class="text-muted">{{ t('reader.to') }}</span>
      <span class="truncate select-text">
        <template
          v-for="(to, index) in message.to"
          :key="to.address"
        >
          <span v-if="index">, </span>
          <span
            v-if="to.name"
            class="text-foreground"
          >{{ `${to.name} ` }}</span>
          <span :class="to.name ? 'text-muted' : 'text-foreground'">{{ to.name ? `<${to.address}>` : to.address }}</span>
        </template>
      </span>
      <span class="flex items-center justify-end gap-1">
        <span class="mr-1 flex items-center gap-1 text-muted">
          <Icon
            name="lucide:folder"
            size="15"
            aria-hidden="true"
          />{{ message.inbox }}
        </span>
        <span
          v-for="tag in message.tags"
          :key="tag"
          class="rounded-md bg-fill px-1.5 text-muted"
        >{{ tag }}</span>
      </span>
    </div>

    <ReaderFactsRow
      v-if="hasFacts(facts)"
      :facts="facts"
    />
  </div>
</template>
