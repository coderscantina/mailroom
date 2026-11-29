<script setup lang="ts">
// Ported from prototypes/inbox/src/shell/AppFrame.vue, after Holocron's AppLayout: the sidebar
// on the frame, one inset canvas. Below 1024px the sidebar moves into a drawer and the canvas
// takes the whole viewport.
import MailSidebar from '~/components/shell/MailSidebar.vue'
import PaneResizer from '~/components/shell/PaneResizer.vue'
import SkipLink from '~/components/shell/SkipLink.vue'
import { Sheet, SheetContent, SheetDescription, SheetTitle } from '~/components/ui/sheet'
import { useInboxesLive } from '~/composables/useInboxes'
import { useShell } from '~/composables/useShell'
import { useI18n } from '~/plugins/i18n'

const { t } = useI18n()
const shell = useShell()
const route = useRoute()
useInboxesLive()

// A drawer that survives the navigation it triggered covers the page just asked for.
watch(
  () => route.fullPath,
  () => {
    shell.drawerOpen.value = false
  }
)
</script>

<template>
  <div
    data-demo="app"
    class="flex h-svh overflow-hidden bg-sidebar text-sm"
  >
    <SkipLink />
    <aside
      data-frame
      data-demo="sidebar"
      class="relative hidden shrink-0 flex-col bg-sidebar text-sidebar-foreground lg:flex"
      :style="{ width: `${shell.sidebarWidth.value.value}px` }"
    >
      <MailSidebar />
      <PaneResizer
        :label="t('shell.resizeSidebar')"
        :size="shell.sidebarWidth"
      />
    </aside>

    <Sheet v-model:open="shell.drawerOpen.value">
      <SheetContent
        side="left"
        data-frame
        data-demo="drawer"
        class="flex w-[min(18rem,85vw)] flex-col gap-0 border-sidebar-border bg-sidebar p-0 pt-safe pb-safe text-sidebar-foreground"
      >
        <SheetTitle class="sr-only">{{ t('shell.mailboxes') }}</SheetTitle>
        <SheetDescription class="sr-only">{{ t('shell.drawerDescription') }}</SheetDescription>
        <MailSidebar @navigate="shell.drawerOpen.value = false" />
      </SheetContent>
    </Sheet>

    <main
      id="main-content"
      tabindex="-1"
      class="flex min-w-0 flex-1 overflow-hidden bg-surface focus:outline-none lg:my-shell-inset lg:mr-shell-inset lg:rounded-canvas"
    >
      <slot />
    </main>
  </div>
</template>
