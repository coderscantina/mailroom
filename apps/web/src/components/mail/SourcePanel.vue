<script setup lang="ts">
// The raw message with its headers and MIME boundaries set apart. Long messages show their
// first megabyte; the raw download has the rest.
import { messageUrl } from '~/api/client'
import { sourceLines } from '~/components/mail/source'
import { formatBytes } from '~/components/mail/format'
import { Spinner } from '~/components/ui/spinner'
import { useSource } from '~/composables/useMessages'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ id: string }>()

const { t } = useI18n()
const MAX_CHARS = 1024 * 1024

const source = useSource(() => props.id, true)
const cut = computed(() => (source.data.value?.length ?? 0) > MAX_CHARS)
const lines = computed(() => sourceLines((source.data.value ?? '').slice(0, MAX_CHARS)))
</script>

<template>
  <div
    data-demo="source"
    class="font-mono text-[13px] leading-5"
  >
    <div
      v-if="source.isPending.value"
      class="flex h-full items-center justify-center text-muted"
    >
      <Spinner />
    </div>
    <template v-else>
      <p
        v-if="cut"
        class="border-b border-divider px-6 py-2 font-sans text-sm text-muted"
      >
        {{ t('reader.sourceCut', { size: formatBytes(MAX_CHARS) }) }}
        <a
          class="text-primary underline underline-offset-4"
          :href="messageUrl(id, 'raw', { download: '1' })"
        >{{ t('reader.raw') }}</a>
      </p>
      <pre class="p-6 whitespace-pre-wrap break-all text-foreground select-text max-md:p-4"><template
        v-for="(line, index) in lines"
        :key="index"
      ><span
        v-if="line.kind === 'header'"
      ><span class="font-semibold text-primary">{{ line.name }}</span>{{ line.value }}</span><span
        v-else-if="line.kind === 'boundary'"
        class="text-muted"
      >{{ line.text }}</span><span v-else>{{ line.text }}</span>{{ '\n' }}</template></pre>
    </template>
  </div>
</template>
