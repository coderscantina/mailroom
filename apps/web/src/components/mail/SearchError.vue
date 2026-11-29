<script setup lang="ts">
// An invalid query, with the bad token marked where it sits in the query.
import type { ApiError } from '~/api/client'

const props = defineProps<{ query: string; error: ApiError }>()

/** The query cut around the error. Positions count code points, as the server does. */
const parts = computed(() => {
  const details = props.error.body.error.details ?? {}
  const chars = Array.from(props.query)
  const position = typeof details.position === 'number' ? details.position : chars.length
  const length = typeof details.length === 'number' ? details.length : 0
  return {
    before: chars.slice(0, position).join(''),
    bad: chars.slice(position, position + length).join(''),
    after: chars.slice(position + length).join(''),
  }
})
</script>

<template>
  <div
    data-demo="search-error"
    role="alert"
    class="mx-3 mb-2 flex shrink-0 flex-col gap-1 rounded-control bg-fill px-3 py-2"
  >
    <p class="truncate font-mono text-xs whitespace-pre text-foreground select-text">
      <span>{{ parts.before }}</span>
      <mark class="rounded-sm bg-warning-background/25 px-px text-primary underline decoration-warning decoration-wavy underline-offset-4">{{ parts.bad || ' ' }}</mark>
      <span>{{ parts.after }}</span>
    </p>
    <p class="text-warning-background dark:text-warning-foreground">
      {{ error.message }}
    </p>
  </div>
</template>
