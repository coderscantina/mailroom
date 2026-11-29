import { createSharedComposable } from '@vueuse/core'
import { ref } from 'vue'

import { useStoredNumber } from './useStoredNumber'

const useShellBase = () => ({
  /** The sidebar width above 1024px. */
  sidebarWidth: useStoredNumber('mailroom:sidebar-width', 264, 208, 360),
  /** The message list width above 768px. */
  listWidth: useStoredNumber('mailroom:list-width', 368, 280, 560),
  /** The sidebar drawer under 1024px. It always opens closed. */
  drawerOpen: ref(false),
})

/** Layout state the frame, the sidebar and the panes share. */
export const useShell = createSharedComposable(useShellBase)
