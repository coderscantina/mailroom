<script setup lang="ts">
// Adapted from Kit (f447e797, MIT): resources/js/components/app/AppSidebarResizer.vue. Sizes the
// pane it sits in, whichever pane that is.
import { useEventListener } from '@vueuse/core'

import type { useStoredNumber } from '~/composables/useStoredNumber'

const props = defineProps<{
  label: string
  size: ReturnType<typeof useStoredNumber>
}>()

const STEP = 16
const dragging = ref(false)
const handle = ref<HTMLElement | null>(null)
/** The pane's left edge when the drag started, so the width follows the pointer. */
let origin = 0

const stop = () => {
  if (!dragging.value) return
  dragging.value = false
  document.body.style.removeProperty('user-select')
  document.body.style.removeProperty('cursor')
}

const start = (event: PointerEvent) => {
  event.preventDefault()
  origin = handle.value?.parentElement?.getBoundingClientRect().left ?? 0
  dragging.value = true
  // Without this the drag selects the text it passes over and the cursor flickers.
  document.body.style.userSelect = 'none'
  document.body.style.cursor = 'col-resize'
}

useEventListener(window, 'pointermove', (event: PointerEvent) => {
  if (dragging.value) props.size.set(event.clientX - origin)
})
useEventListener(window, 'pointerup', stop)
useEventListener(window, 'pointercancel', stop)

/** Arrow keys move it too: a drag handle nobody can reach is decoration. */
const onKeydown = (event: KeyboardEvent) => {
  const width = props.size.value.value
  if (event.key === 'ArrowLeft') props.size.set(width - STEP)
  else if (event.key === 'ArrowRight') props.size.set(width + STEP)
  else if (event.key === 'Home' || event.key === 'End') props.size.reset()
  else return
  event.preventDefault()
}
</script>

<template>
  <div
    ref="handle"
    role="separator"
    aria-orientation="vertical"
    tabindex="0"
    :aria-label="label"
    :aria-valuenow="size.value.value"
    :aria-valuemin="size.min"
    :aria-valuemax="size.max"
    class="absolute inset-y-0 -right-1 z-20 w-2 cursor-col-resize touch-none after:absolute after:inset-y-0 after:left-1/2 after:w-px after:-translate-x-1/2 after:bg-accent-text after:opacity-0 after:transition-opacity after:duration-200 hover:after:opacity-100 focus-visible:outline-none focus-visible:after:opacity-100"
    :class="dragging && 'after:opacity-100'"
    @pointerdown="start"
    @dblclick="size.reset()"
    @keydown="onKeydown"
  />
</template>
