<script setup lang="ts">
// The reader's "Links and codes" tab: codes first, primary first, then links in document
// order, each with its kind, the primary marker and a copy button. The reader disables the
// tab when a message has neither.
import Icon from '~/components/Icon.vue'
import { useCopy } from '~/components/mail/useCopy'
import type { MessageDetail } from '~/generated'
import { useI18n } from '~/plugins/i18n'

defineProps<{ message: MessageDetail }>()

const { t } = useI18n()
const { copied, copy } = useCopy()

const row = 'flex items-center gap-4 border-b border-divider px-5 py-3 max-sm:gap-3 max-sm:px-4'
const label = 'flex w-36 shrink-0 flex-col items-start gap-0.5 text-muted max-sm:w-24'
const iconButton =
  'grid size-8 shrink-0 cursor-pointer place-items-center rounded-control text-muted transition-colors duration-100 hover:bg-fill hover:text-primary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring'
</script>

<template>
  <ul data-demo="links-and-codes">
    <li
      v-for="code in message.codes"
      :key="`code:${code.value}`"
      data-demo="extracted-code"
      :class="row"
    >
      <span :class="label">
        {{ t('extract.code') }}
        <span
          v-if="code.primary"
          data-demo="primary-marker"
          class="text-xs font-medium text-primary"
        >{{ t('extract.primary') }}</span>
      </span>
      <span class="min-w-0 flex-1 truncate font-mono font-semibold tracking-wider text-primary tabular-nums select-all">{{ code.value }}</span>
      <span class="shrink-0 text-muted max-sm:hidden">{{ t(`extract.confidence.${code.confidence}`) }}</span>
      <button
        type="button"
        :class="iconButton"
        :aria-label="t('extract.copyCode', { code: code.value })"
        @click="copy(`code:${code.value}`, code.value)"
      >
        <Icon
          :name="copied === `code:${code.value}` ? 'lucide:check' : 'lucide:copy'"
          size="15"
          aria-hidden="true"
        />
      </button>
    </li>
    <li
      v-for="(link, index) in message.links"
      :key="`link:${index}`"
      data-demo="extracted-link"
      :class="row"
    >
      <span :class="label">
        {{ t(`extract.kinds.${link.kind}`) }}
        <span
          v-if="link.primary"
          data-demo="primary-marker"
          class="text-xs font-medium text-primary"
        >{{ t('extract.primary') }}</span>
      </span>
      <span class="flex min-w-0 flex-1 flex-col">
        <span
          v-if="link.text && link.text !== link.url"
          class="truncate text-primary select-text"
        >{{ link.text }}</span>
        <span
          class="truncate text-muted select-text"
          :title="link.url"
        >{{ link.url }}</span>
      </span>
      <button
        type="button"
        :class="iconButton"
        :aria-label="t('extract.copyLink', { url: link.url })"
        @click="copy(`link:${index}`, link.url)"
      >
        <Icon
          :name="copied === `link:${index}` ? 'lucide:check' : 'lucide:copy'"
          size="15"
          aria-hidden="true"
        />
      </button>
      <a
        :href="link.url"
        target="_blank"
        rel="noopener noreferrer"
        :class="iconButton"
        :aria-label="t('extract.openLink')"
      >
        <Icon
          name="lucide:external-link"
          size="15"
          aria-hidden="true"
        />
      </a>
    </li>
  </ul>
</template>
