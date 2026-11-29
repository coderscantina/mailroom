<script setup lang="ts">
// Ported from prototypes/inbox/src/mail/FactsChips.vue, the settled reader header rule in
// docs/design.md: one row of filled copy controls under From and To. Each copies what it
// shows; the checks close the row as quiet text. `c` and `l` copy the code and the link.
import Icon from '~/components/Icon.vue'
import { linkLabel, type ReaderFacts } from '~/components/mail/facts'
import { useCopy } from '~/components/mail/useCopy'
import { useShortcut } from '~/composables/useShortcuts'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ facts: ReaderFacts }>()

const { t } = useI18n()
const { copied, copy } = useCopy()

const checkLabel = computed(() => {
  const check = props.facts.check
  if (!check || (!check.failed && !check.low)) return t('reader.checksPass')
  const values = { score: check.score, broken: check.broken }
  if (!check.failed) return t('reader.checkFailed', values)
  return check.low ? t('reader.checkFailedBroken', values) : t('reader.checkBroken', values)
})

useShortcut({
  keys: 'c',
  description: () => t('shortcuts.copyCode'),
  enabled: () => props.facts.code !== null,
  handler: () => {
    if (props.facts.code) void copy('code', props.facts.code)
  },
})
useShortcut({
  keys: 'l',
  description: () => t('shortcuts.copyLink'),
  enabled: () => props.facts.link !== null,
  handler: () => {
    if (props.facts.link) void copy('link', props.facts.link.url)
  },
})
</script>

<template>
  <div class="flex flex-wrap items-center gap-2">
    <button
      v-if="facts.code"
      data-demo="copy-code"
      type="button"
      class="flex h-8 cursor-pointer items-center gap-2 rounded-control bg-fill px-2.5 transition-colors duration-100 hover:bg-fill-strong"
      :aria-label="t('reader.copyCode', { code: facts.code })"
      @click="copy('code', facts.code)"
    >
      <span class="text-muted">{{ t('reader.code') }}</span>
      <span class="font-mono font-semibold tracking-wider text-primary tabular-nums select-text">{{ facts.code }}</span>
      <Icon
        :name="copied === 'code' ? 'lucide:check' : 'lucide:copy'"
        size="15"
        class="text-muted"
        aria-hidden="true"
      />
    </button>

    <div
      v-if="facts.link"
      data-demo="copy-link"
      class="flex h-8 max-w-full min-w-0 items-center rounded-control bg-fill max-sm:order-last max-sm:basis-full"
    >
      <button
        type="button"
        class="flex h-full min-w-0 cursor-pointer items-center gap-2 rounded-l-control pr-2 pl-2.5 transition-colors duration-100 hover:bg-fill-strong max-sm:flex-1"
        :title="facts.link.url"
        @click="copy('link', facts.link.url)"
      >
        <span class="sr-only">{{ t('reader.copyLink') }}</span>
        <span class="shrink-0 text-muted">{{ t(`extract.linkKinds.${facts.link.kind}`) }}</span>
        <span class="min-w-0 truncate text-left text-foreground max-sm:flex-1">{{ linkLabel(facts.link.url) }}</span>
        <Icon
          :name="copied === 'link' ? 'lucide:check' : 'lucide:copy'"
          size="15"
          class="shrink-0 text-muted"
          aria-hidden="true"
        />
      </button>
      <a
        :href="facts.link.url"
        target="_blank"
        rel="noopener noreferrer"
        class="flex h-full shrink-0 items-center rounded-r-control border-l border-hairline px-2 text-muted transition-colors duration-100 hover:bg-fill-strong hover:text-primary"
        :aria-label="t('reader.openLink')"
      >
        <Icon
          name="lucide:external-link"
          size="15"
        />
      </a>
    </div>

    <span
      v-if="facts.check"
      data-demo="check-status"
      class="ml-auto flex items-center gap-1.5 whitespace-nowrap"
      :class="facts.check.failed ? 'font-medium text-warning-background dark:text-warning-foreground' : 'text-muted'"
    >
      <Icon
        v-if="facts.check.failed || !facts.check.low"
        :name="facts.check.failed ? 'lucide:triangle-alert' : 'lucide:check'"
        size="16"
        aria-hidden="true"
      />
      {{ checkLabel }}
    </span>
  </div>
</template>
