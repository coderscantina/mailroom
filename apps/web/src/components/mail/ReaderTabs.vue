<script setup lang="ts">
// The reader's tabs, ported from prototypes/inbox/src/mail/ReaderBody.vue. A tab with nothing
// to show is disabled, not hidden, so positions hold between messages. `1` to `7` switch tabs;
// the last one picked is kept.
import AttachmentsPanel from '~/components/mail/AttachmentsPanel.vue'
import ChecksTab from '~/components/mail/ChecksTab.vue'
import HeadersPanel from '~/components/mail/HeadersPanel.vue'
import HtmlPanel from '~/components/mail/HtmlPanel.vue'
import LinksAndCodesTab from '~/components/mail/LinksAndCodesTab.vue'
import SourcePanel from '~/components/mail/SourcePanel.vue'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '~/components/ui/tabs'
import { useShortcut } from '~/composables/useShortcuts'
import type { MessageDetail } from '~/generated'
import { type MessageKey, useI18n } from '~/plugins/i18n'

const props = defineProps<{ message: MessageDetail }>()

const { t } = useI18n()

const tabIds = ['html', 'text', 'source', 'headers', 'attachments', 'links', 'checks'] as const
type TabId = (typeof tabIds)[number]

const labels: Record<TabId, MessageKey> = {
  html: 'reader.tabs.html',
  text: 'reader.tabs.text',
  source: 'reader.tabs.source',
  headers: 'reader.tabs.headers',
  attachments: 'reader.tabs.attachments',
  links: 'reader.tabs.links',
  checks: 'reader.tabs.checks',
}

const STORAGE_KEY = 'mailroom:reader-tab'
const isTab = (value: unknown): value is TabId => tabIds.some((id) => id === value)
const readStored = (): TabId => {
  try {
    const stored = window.localStorage.getItem(STORAGE_KEY)
    return isTab(stored) ? stored : 'html'
  } catch {
    return 'html'
  }
}
const preferred = ref<TabId>(readStored())

const tabs = computed(() => {
  const message = props.message
  const attachments = message.attachments.length
  const available: Record<TabId, boolean> = {
    html: message.has_html,
    text: message.text !== null,
    source: true,
    headers: true,
    attachments: attachments > 0,
    links: message.links.length + message.codes.length > 0,
    checks: message.has_html || message.links.length > 0,
  }
  return tabIds.map((id) => ({
    id,
    label: t(labels[id]),
    disabled: !available[id],
    count: id === 'attachments' && attachments > 0 ? attachments : null,
  }))
})

/** The kept tab when this message has it, else the first one it has. */
const active = computed<TabId>({
  get: () => {
    const usable = tabs.value.filter((tab) => !tab.disabled)
    return usable.some((tab) => tab.id === preferred.value) ? preferred.value : (usable[0]?.id ?? 'source')
  },
  set: (next) => {
    preferred.value = next
    try {
      window.localStorage.setItem(STORAGE_KEY, next)
    } catch {
      // The choice still applies for this session.
    }
  },
})

const select = (value: unknown) => {
  if (isTab(value)) active.value = value
}

tabIds.forEach((id, index) => {
  useShortcut({
    keys: String(index + 1),
    description: () => t('shortcuts.tab', { tab: t(labels[id]) }),
    enabled: () => !tabs.value[index]?.disabled,
    handler: () => (active.value = id),
  })
})

const panel = 'h-full overflow-auto rounded-panel border border-hairline bg-card scrollbar-thin'
</script>

<template>
  <Tabs
    :model-value="active"
    class="flex min-h-0 flex-1 flex-col"
    @update:model-value="select"
  >
    <div
      data-demo="tabs"
      class="@container shrink-0 px-6 select-none max-md:px-4"
    >
      <TabsList class="w-full">
        <TabsTrigger
          v-for="tab in tabs"
          :key="tab.id"
          :value="tab.id"
          :disabled="tab.disabled"
          class="px-3 text-sm @max-[40rem]:px-2"
        >
          {{ tab.label }}
          <span
            v-if="tab.count"
            class="text-muted tabular-nums"
          >{{ tab.count }}</span>
        </TabsTrigger>
      </TabsList>
    </div>

    <div class="min-h-0 flex-1 px-6 pt-1 pb-6 max-md:px-4 max-md:pb-4">
      <TabsContent
        value="html"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <HtmlPanel :message="message" />
      </TabsContent>
      <TabsContent
        value="text"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <pre
          data-demo="text"
          :class="[panel, 'p-6 font-sans text-sm whitespace-pre-wrap text-primary select-text max-md:p-4']"
        >{{ message.text }}</pre>
      </TabsContent>
      <TabsContent
        value="source"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <SourcePanel
          :id="message.id"
          :class="panel"
        />
      </TabsContent>
      <TabsContent
        value="headers"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <HeadersPanel
          :message="message"
          :class="panel"
        />
      </TabsContent>
      <TabsContent
        value="attachments"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <AttachmentsPanel
          :message="message"
          :class="panel"
        />
      </TabsContent>
      <TabsContent
        value="links"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <LinksAndCodesTab
          :message="message"
          :class="panel"
        />
      </TabsContent>
      <TabsContent
        value="checks"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <ChecksTab
          :message="message"
          :class="panel"
        />
      </TabsContent>
    </div>
  </Tabs>
</template>
