import { createSharedComposable, useIntervalFn } from '@vueuse/core'
import { ref } from 'vue'

/** The current time, updated every minute, so "Today" and "Yesterday" turn over at midnight. */
export const useNow = createSharedComposable(() => {
  const now = ref(new Date())
  useIntervalFn(() => (now.value = new Date()), 60_000)
  return now
})
