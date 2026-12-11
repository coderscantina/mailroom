<script setup lang="ts">
// The releases of the open message, newest first: to whom, when and the relay's answer. A
// failed release is the one that gets color.
import Icon from '~/components/Icon.vue'
import { formatWhen } from '~/components/mail/format'
import type { Release } from '~/generated'
import { useI18n } from '~/plugins/i18n'

/** Releases shown; older ones stay in the API. */
const SHOWN = 3

const props = defineProps<{ releases: Release[]; now: Date }>()

const { t, dateLocale } = useI18n()
const words = computed(() => ({ today: t('mail.today'), yesterday: t('mail.yesterday') }))
const latest = computed(() => [...props.releases].reverse().slice(0, SHOWN))
</script>

<template>
  <ul
    data-demo="release-history"
    class="flex flex-col gap-1"
  >
    <li
      v-for="release in latest"
      :key="release.id"
      :data-ok="release.ok"
      class="flex min-w-0 items-center gap-2"
      :class="release.ok ? 'text-muted' : 'text-destructive'"
    >
      <Icon
        :name="release.ok ? 'lucide:forward' : 'lucide:circle-x'"
        size="15"
        class="shrink-0"
        aria-hidden="true"
      />
      <span class="shrink-0">{{
        t(release.ok ? 'release.sentTo' : 'release.failedTo', {
          to: release.to.join(', '),
          when: formatWhen(release.at, now, dateLocale, words),
        })
      }}</span>
      <span
        class="min-w-0 truncate font-mono text-xs select-text"
        :title="release.reply"
      >{{ release.reply }}</span>
    </li>
  </ul>
</template>
