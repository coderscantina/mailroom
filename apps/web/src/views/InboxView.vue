<script setup lang="ts">
// The inbox: message list and reader inside the frame's canvas. The list is resizable above
// 768px; below it, the route's message picks which of the two steps shows.
import ConfirmDialog from '~/components/mail/ConfirmDialog.vue'
import ListPane from '~/components/mail/ListPane.vue'
import ReaderPane from '~/components/mail/ReaderPane.vue'
import TagEditor from '~/components/mail/TagEditor.vue'
import RulesDialog from '~/components/rules/RulesDialog.vue'
import PaneResizer from '~/components/shell/PaneResizer.vue'
import { useShell } from '~/composables/useShell'
import { useI18n } from '~/plugins/i18n'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const shell = useShell()

const inbox = computed(() => (typeof route.params.inbox === 'string' ? route.params.inbox : null))
const message = computed(() => (typeof route.params.message === 'string' ? route.params.message : null))

watchEffect(() => {
  document.title = inbox.value ? `${inbox.value} · Mailroom` : `${t('shell.allInboxes')} · Mailroom`
})

const list = useTemplateRef<InstanceType<typeof ListPane>>('list')

const back = () =>
  router.push(inbox.value ? { name: 'inbox', params: { inbox: inbox.value } } : { name: 'all' })
</script>

<template>
  <div class="flex min-w-0 flex-1">
    <div
      class="relative flex w-full shrink-0 md:w-[min(var(--list-width),50%)] md:border-r md:border-hairline"
      :class="message && 'max-md:hidden'"
      :style="{ '--list-width': `${shell.listWidth.value.value}px` }"
    >
      <ListPane
        ref="list"
        :inbox="inbox"
        :message="message"
        class="flex-1"
      />
      <PaneResizer
        class="max-md:hidden"
        :label="t('shell.resizeList')"
        :size="shell.listWidth"
      />
    </div>
    <ReaderPane
      :message="message"
      :class="!message && 'max-md:hidden'"
      @back="back"
      @delete="(id) => list?.removeIds([id])"
    />
    <ConfirmDialog />
    <TagEditor />
    <RulesDialog />
  </div>
</template>
