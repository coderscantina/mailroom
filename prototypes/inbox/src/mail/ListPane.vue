<script setup lang="ts">
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import { groupByDay } from '~/mail/format'
import MessageRowA from '~/mail/MessageRowA.vue'
import { useMailbox } from '~/mail/useMailbox'

const mailbox = useMailbox()
const groups = computed(() => groupByDay(mailbox.visible.value))

const scope = computed(() => mailbox.activeInbox.value ?? (mailbox.activeTag.value ? `#${mailbox.activeTag.value}` : 'all inboxes'))
const search = ref<HTMLInputElement | null>(null)

/** `/` focuses search, Escape clears it and leaves the field. */
const onKey = (event: KeyboardEvent) => {
  if (event.key === '/' && document.activeElement?.tagName !== 'INPUT') {
    event.preventDefault()
    search.value?.focus()
  }
}
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))

const demoAttr = (id: string) =>
  id === mailbox.selectedId.value ? 'row-selected' : id === mailbox.demoUnreadId.value ? 'row-unread' : undefined
</script>

<template>
  <section
    data-demo="list"
    aria-label="Messages"
    class="@container flex min-h-0 min-w-0 flex-col select-none"
  >
    <div class="flex h-16 shrink-0 items-center gap-2 px-3">
      <Button
        variant="ghost"
        size="icon"
        class="text-muted lg:hidden"
        aria-label="Open mailboxes"
        @click="mailbox.drawerOpen.value = true"
      >
        <Icon name="lucide:menu" />
      </Button>
      <label class="flex h-shell-control min-w-0 flex-1 items-center gap-2.5 rounded-control bg-fill px-3 text-sm text-muted focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-ring">
        <Icon
          name="lucide:search"
          size="16"
          class="shrink-0"
          aria-hidden="true"
        />
        <input
          ref="search"
          type="search"
          :placeholder="`Search ${scope}`"
          class="min-w-0 flex-1 bg-transparent text-primary outline-none placeholder:text-muted"
          @keydown.escape="search?.blur()"
        >
        <kbd class="shrink-0 rounded-sm bg-fill-strong px-1.5 py-0.5 text-2xs">/</kbd>
      </label>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto scrollbar-thin pb-3">
      <section
        v-for="group in groups"
        :key="group.label"
        :aria-label="group.label"
      >
        <h3
          class="sticky top-0 z-10 flex h-9 items-center bg-surface px-6 pt-2 text-[0.8125rem] text-muted"
        >
          {{ group.label }}
        </h3>
        <ul class="flex flex-col gap-px px-2">
          <li
            v-for="message in group.messages"
            :key="message.id"
          >
            <button
              type="button"
              class="block w-full cursor-pointer rounded-control text-left transition-colors duration-150 ease-butter"
              :class="message.id === mailbox.selectedId.value ? 'bg-fill' : 'hover:bg-fill/60'"
              :aria-current="message.id === mailbox.selectedId.value ? 'true' : undefined"
              :data-demo="demoAttr(message.id)"
              @click="mailbox.select(message.id)"
            >
              <MessageRowA
                :message="message"
                :selected="message.id === mailbox.selectedId.value"
              />
            </button>
          </li>
        </ul>
      </section>
    </div>
  </section>
</template>
