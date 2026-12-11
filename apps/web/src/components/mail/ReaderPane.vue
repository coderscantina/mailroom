<script setup lang="ts">
// The reader: the settled header, then the tabs. Under 768px it is the second step after the
// list, with a back action. Opening a message marks it read.
import { messageUrl } from '~/api/client'
import Icon from '~/components/Icon.vue'
import ReaderHeader from '~/components/mail/ReaderHeader.vue'
import ReleaseDialog from '~/components/mail/ReleaseDialog.vue'
import ReleaseHistory from '~/components/mail/ReleaseHistory.vue'
import ReaderTabs from '~/components/mail/ReaderTabs.vue'
import { primaryFacts } from '~/components/mail/extracted'
import { checkFacts, type ReaderFacts } from '~/components/mail/facts'
import { Button } from '~/components/ui/button'
import InboxEmpty from '~/components/mail/InboxEmpty.vue'
import { EmptyState } from '~/components/ui/empty-state'
import { Spinner } from '~/components/ui/spinner'
import { useInfo } from '~/composables/useInboxes'
import { useHtmlCheck, useLinkCheck } from '~/composables/useChecks'
import { markRead } from '~/composables/useMessageActions'
import { useMessage } from '~/composables/useMessages'
import { useNow } from '~/composables/useNow'
import { useTagEditor } from '~/composables/useTags'
import { useI18n } from '~/plugins/i18n'

/** `guide` names an empty inbox whose sending guide fills the pane while no message is open. */
const props = defineProps<{ message: string | null; guide?: string | null }>()
const emit = defineEmits<{ back: []; delete: [id: string] }>()

const { t } = useI18n()
const now = useNow()
const detail = useMessage(() => props.message)
const info = useInfo()
const tagEditor = useTagEditor()
const canRelease = computed(() => Boolean(info.data.value?.relay))
const releasing = ref(false)

// The checks follow the message the header shows, which stays up while the next one loads.
const shownId = () => detail.data.value?.id ?? null
const htmlCheck = useHtmlCheck(shownId, () => detail.data.value?.has_html ?? false)
const linkCheck = useLinkCheck(shownId, () => (detail.data.value?.links.length ?? 0) > 0)

const facts = computed<ReaderFacts>(() => {
  const message = detail.data.value
  return {
    ...primaryFacts(message?.links ?? [], message?.codes ?? []),
    check: checkFacts(htmlCheck.data.value, linkCheck.data.value),
  }
})

// Reading never changes the flag on the server; the reader marks a message read when it
// opens. Only once per opening, so `u` can mark the open message unread again.
let opened: string | null = null
watch(
  () => detail.data.value,
  (message) => {
    if (!message || message.id !== props.message || message.id === opened) return
    opened = message.id
    if (!message.read) void markRead([message.id], true)
  }
)

const downloadRaw = () => {
  if (props.message) window.location.assign(messageUrl(props.message, 'raw', { download: '1' }))
}

const remove = () => {
  if (props.message) emit('delete', props.message)
}
</script>

<template>
  <section
    data-demo="reader"
    :aria-label="t('reader.label')"
    class="flex min-w-0 flex-1 flex-col"
  >
    <h1 class="sr-only md:hidden">{{ t('reader.label') }}</h1>
    <div class="flex h-14 shrink-0 items-center gap-1 px-2 select-none md:hidden">
      <Button
        variant="ghost"
        class="text-muted"
        data-demo="back"
        @click="emit('back')"
      >
        <Icon name="lucide:arrow-left" />
        {{ t('reader.back') }}
      </Button>
    </div>
    <div
      v-if="message && detail.data.value && !detail.isError.value"
      class="flex min-h-0 flex-1 flex-col"
    >
      <div
        data-demo="reader-header"
        class="shrink-0 px-6 pt-5 pb-5 max-md:px-4 max-md:pt-1"
      >
        <ReaderHeader
          :message="detail.data.value"
          :facts="facts"
          :now="now"
          :can-release="canRelease"
          @read="markRead([detail.data.value.id], !detail.data.value.read)"
          @tags="detail.data.value && tagEditor.open([detail.data.value])"
          @release="releasing = true"
          @raw="downloadRaw"
          @delete="remove"
        />
        <ReleaseHistory
          v-if="detail.data.value.releases.length > 0"
          class="mt-3"
          :releases="detail.data.value.releases"
          :now="now"
        />
      </div>
      <ReaderTabs :message="detail.data.value" />
      <ReleaseDialog
        v-if="canRelease"
        v-model:open="releasing"
        :message="detail.data.value"
      />
    </div>
    <div
      v-else-if="message && detail.isPending.value"
      class="flex flex-1 items-center justify-center text-muted"
    >
      <Spinner />
    </div>
    <div
      v-else
      class="flex min-h-0 flex-1 flex-col overflow-y-auto px-6 scrollbar-thin max-md:px-4"
    >
      <InboxEmpty
        v-if="!message && guide"
        :inbox="guide"
        class="my-auto"
      />
      <EmptyState
        v-else
        data-demo="reader-empty"
        :icon="message ? 'lucide:mail-x' : 'lucide:mail-open'"
        class="my-auto border-0 select-none"
        :title="message ? t('reader.missing') : t('reader.empty')"
        :description="message ? t('reader.missingHint') : t('reader.emptyHint')"
      />
    </div>
  </section>
</template>
