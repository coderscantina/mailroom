<script setup lang="ts">
// Subject, From and To, the inbox and tags, as a mail client shows them, then the test facts
// as a row of copy controls.
import { formatWhen } from '~/mail/format'
import Icon from '~/components/Icon.vue'
import ReaderActions from '~/mail/ReaderActions.vue'
import FactsChips from '~/mail/FactsChips.vue'
import type { Message } from '~/mail/types'

defineProps<{ message: Message }>()
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="flex items-start gap-4">
      <h1 class="min-w-0 flex-1 pt-0.5 text-xl font-semibold text-primary select-text">
        {{ message.subject }}
      </h1>
      <ReaderActions />
    </div>

    <div class="grid grid-cols-[3rem_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-1.5">
      <span class="text-muted">From</span>
      <span class="truncate select-text">
        <span class="font-medium text-primary">{{ message.from.name }}</span>
        <span class="text-muted"> &lt;{{ message.from.address }}&gt;</span>
      </span>
      <time
        class="text-right text-muted tabular-nums"
        :datetime="message.receivedAt"
      >{{ formatWhen(message.receivedAt) }}</time>

      <span class="text-muted">To</span>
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
        <span
          class="mr-1 flex items-center gap-1 text-muted"
        >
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

    <FactsChips :message="message" />
  </div>
</template>
