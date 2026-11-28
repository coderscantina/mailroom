<script setup lang="ts">
// After Holocron's AppLayout: the sidebar on the frame, one inset canvas. Below 1024px the
// sidebar moves into a drawer and the canvas takes the whole viewport.
import { Sheet, SheetContent, SheetDescription, SheetTitle } from '~/components/ui/sheet'
import { useMailbox } from '~/mail/useMailbox'
import MailSidebar from '~/shell/MailSidebar.vue'

const { drawerOpen } = useMailbox()
</script>

<template>
  <div
    data-demo="app"
    class="flex h-svh overflow-hidden bg-sidebar text-sm"
  >
    <aside
      data-frame
      data-demo="sidebar"
      class="hidden w-62 shrink-0 flex-col bg-sidebar text-sidebar-foreground lg:flex"
    >
      <MailSidebar />
    </aside>

    <Sheet v-model:open="drawerOpen">
      <SheetContent
        side="left"
        data-frame
        class="flex w-[min(18rem,85vw)] flex-col gap-0 border-sidebar-border bg-sidebar p-0 pt-safe pb-safe text-sidebar-foreground"
      >
        <SheetTitle class="sr-only">Mailboxes</SheetTitle>
        <SheetDescription class="sr-only">Inboxes and tags</SheetDescription>
        <MailSidebar />
      </SheetContent>
    </Sheet>

    <main class="flex min-w-0 flex-1 overflow-hidden bg-surface lg:my-shell-inset lg:mr-shell-inset lg:rounded-canvas">
      <slot />
    </main>
  </div>
</template>
