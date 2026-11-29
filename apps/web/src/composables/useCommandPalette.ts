// Adapted from Kit (f447e797, MIT): resources/js/composables/useCommandPalette.ts.
import { ref } from 'vue'

/** Open state of the single palette mounted in App.vue, shared by its trigger and shortcut. */
const isOpen = ref(false)

/** `inboxes` shows only the inbox list, as `g i` opens it. */
export type PaletteMode = 'all' | 'inboxes'
const mode = ref<PaletteMode>('all')

export function useCommandPalette() {
  return {
    isOpen,
    mode,
    open: (next: PaletteMode = 'all'): void => {
      mode.value = next
      isOpen.value = true
    },
    close: (): void => {
      isOpen.value = false
    },
    toggle: (): void => {
      mode.value = 'all'
      isOpen.value = !isOpen.value
    },
  }
}
