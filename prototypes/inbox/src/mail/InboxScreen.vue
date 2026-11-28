<script setup lang="ts">
// The inbox: sidebar frame, message list and reader.
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import ListPane from '~/mail/ListPane.vue'
import ReaderBody from '~/mail/ReaderBody.vue'
import ReaderHeader from '~/mail/ReaderHeader.vue'
import { useMailbox } from '~/mail/useMailbox'
import AppFrame from '~/shell/AppFrame.vue'

const mailbox = useMailbox()

/** `j` and `k` move through the list. */
const onKey = (event: KeyboardEvent) => {
  if (event.metaKey || event.ctrlKey || event.altKey || document.activeElement?.tagName === 'INPUT') return
  if (event.key === 'j') mailbox.move(1)
  if (event.key === 'k') mailbox.move(-1)
}
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))
</script>

<template>
  <AppFrame>
    <ListPane
      class="w-full shrink-0 md:w-80 md:border-r md:border-hairline xl:w-[23rem] 2xl:w-[26rem]"
      :class="mailbox.step.value === 'reader' && 'max-md:hidden'"
    />

    <section
      v-if="mailbox.selected.value"
      data-demo="reader"
      aria-label="Message"
      class="flex min-w-0 flex-1 flex-col"
      :class="mailbox.step.value === 'list' && 'max-md:hidden'"
    >
      <div class="flex h-14 shrink-0 items-center gap-1 px-2 select-none md:hidden">
        <Button
          variant="ghost"
          class="text-muted"
          @click="mailbox.step.value = 'list'"
        >
          <Icon name="lucide:arrow-left" />
          Messages
        </Button>
      </div>
      <div
        data-demo="reader-header"
        class="shrink-0 px-6 pt-5 pb-5 max-md:px-4 max-md:pt-1"
      >
        <ReaderHeader :message="mailbox.selected.value" />
      </div>
      <ReaderBody :message="mailbox.selected.value" />
    </section>
  </AppFrame>
</template>
