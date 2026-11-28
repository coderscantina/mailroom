<script setup lang="ts">
// One row of filled controls under From and To. Each one copies what it
// shows; checks close the row as quiet text.
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import type { Message } from '~/mail/types'
import { useFacts } from '~/mail/useFacts'

const props = defineProps<{ message: Message }>()
const { copied, copy, code, link, failed, broken, linkLabel, linkKind } = useFacts(() => props.message)
</script>

<template>
  <div class="flex flex-wrap items-center gap-2">
    <button
      v-if="code"
      type="button"
      class="flex h-8 cursor-pointer items-center gap-2 rounded-control bg-fill px-2.5 transition-colors duration-100 hover:bg-fill-strong"
      :aria-label="`Copy code ${code.value}`"
      @click="copy('code', code.value)"
    >
      <span class="text-muted">Code</span>
      <span class="font-mono font-semibold tracking-wider text-primary tabular-nums">{{ code.value }}</span>
      <Icon
        :name="copied === 'code' ? 'lucide:check' : 'lucide:copy'"
        size="15"
        class="text-muted"
        aria-hidden="true"
      />
    </button>

    <div
      v-if="link"
      class="flex h-8 min-w-0 max-w-full items-center rounded-control bg-fill max-sm:order-last max-sm:basis-full"
    >
      <button
        type="button"
        class="flex h-full min-w-0 cursor-pointer items-center gap-2 rounded-l-control pr-2 pl-2.5 transition-colors duration-100 hover:bg-fill-strong max-sm:flex-1"
        aria-label="Copy link"
        :title="link.url"
        @click="copy('link', link.url)"
      >
        <span class="shrink-0 text-muted first-letter:uppercase">{{ linkKind }}</span>
        <span class="min-w-0 truncate text-left text-foreground max-sm:flex-1">{{ linkLabel }}</span>
        <Icon
          :name="copied === 'link' ? 'lucide:check' : 'lucide:copy'"
          size="15"
          class="shrink-0 text-muted"
          aria-hidden="true"
        />
      </button>
      <a
        :href="link.url"
        target="_blank"
        rel="noopener"
        class="flex h-full shrink-0 items-center rounded-r-control border-l border-hairline px-2 text-muted transition-colors duration-100 hover:bg-fill-strong hover:text-primary"
        aria-label="Open link in a new tab"
      >
        <Icon
          name="lucide:external-link"
          size="15"
        />
      </a>
    </div>

    <span
      class="ml-auto flex items-center gap-1.5 whitespace-nowrap"
      :class="failed ? 'font-medium text-warning-background dark:text-warning-foreground' : 'text-muted'"
    >
      <Icon
        :name="failed ? 'lucide:triangle-alert' : 'lucide:check'"
        size="16"
        aria-hidden="true"
      />
      <template v-if="failed">HTML {{ message.htmlCheck.score }}<template v-if="broken">, {{ broken }} broken</template></template>
      <template v-else>Checks pass</template>
    </span>
  </div>
</template>
