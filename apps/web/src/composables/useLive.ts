import { onScopeDispose, toValue, watch, type MaybeRefOrGetter } from 'vue'

import { live, type LiveListener } from '~/api/live'

/** Follows a live topic for the life of the calling scope. A `null` topic follows nothing. */
export function useLive(topic: MaybeRefOrGetter<string | null>, listener: LiveListener): void {
  let leave: (() => void) | null = null
  watch(
    () => toValue(topic),
    (name) => {
      leave?.()
      leave = name ? live.follow(name, listener) : null
    },
    { immediate: true }
  )
  onScopeDispose(() => leave?.())
}
