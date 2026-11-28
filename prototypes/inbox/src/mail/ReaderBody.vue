<script setup lang="ts">
// The reader's tabs, shared by every message. A tab with nothing to show is disabled, not
// hidden, so positions hold between messages. `1` to `7` switch tabs.
import Icon from '~/components/Icon.vue'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '~/components/ui/tabs'
import { formatBytes } from '~/mail/format'
import { htmlFor } from '~/mail/html'
import { headersFor, sourceFor, textFor } from '~/mail/parts'
import { brokenLinks, type Message } from '~/mail/types'

const props = defineProps<{ message: Message }>()

const tab = ref('html')
const extracted = computed(() => props.message.codes.length + props.message.links.length)
const tabs = computed(() => [
  { value: 'html', label: 'HTML' },
  { value: 'text', label: 'Text' },
  { value: 'source', label: 'Source' },
  { value: 'headers', label: 'Headers' },
  { value: 'attachments', label: 'Attachments', count: props.message.attachments.length },
  { value: 'links', label: 'Links and codes', count: extracted.value },
  { value: 'checks', label: 'Checks' },
])

watch(
  () => props.message.id,
  () => {
    if (tabs.value.find((entry) => entry.value === tab.value)?.count === 0) tab.value = 'html'
  }
)

const onKey = (event: KeyboardEvent) => {
  if (event.metaKey || event.ctrlKey || event.altKey || document.activeElement?.tagName === 'INPUT') return
  const target = tabs.value[Number(event.key) - 1]
  if (target && target.count !== 0) tab.value = target.value
}
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))

const panel = 'h-full overflow-auto rounded-panel border border-hairline bg-card scrollbar-thin'
</script>

<template>
  <Tabs
    v-model="tab"
    class="flex min-h-0 flex-1 flex-col"
  >
    <div
      data-demo="tabs"
      class="@container shrink-0 px-6 select-none max-md:px-4"
    >
      <TabsList class="w-full">
        <TabsTrigger
          v-for="entry in tabs"
          :key="entry.value"
          :value="entry.value"
          :disabled="entry.count === 0"
          class="px-3 text-sm @max-[40rem]:px-2"
        >
          {{ entry.label }}
          <span
            v-if="entry.count"
            class="text-muted tabular-nums"
          >{{ entry.count }}</span>
        </TabsTrigger>
      </TabsList>
    </div>

    <div class="min-h-0 flex-1 px-6 pt-1 pb-6 max-md:px-4 max-md:pb-4">
      <TabsContent
        value="html"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <div class="h-full overflow-hidden rounded-panel border border-hairline bg-[#f3f4f6]">
          <iframe
            :key="message.id"
            :srcdoc="htmlFor(message)"
            sandbox=""
            title="HTML body"
            class="block size-full"
          />
        </div>
      </TabsContent>

      <TabsContent
        value="text"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <pre :class="[panel, 'p-6 font-sans text-sm whitespace-pre-wrap text-primary select-text']">{{ textFor(message) }}</pre>
      </TabsContent>

      <TabsContent
        value="source"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <pre :class="[panel, 'p-6 font-mono text-[13px] leading-5 text-foreground select-text']">{{ sourceFor(message) }}</pre>
      </TabsContent>

      <TabsContent
        value="headers"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <dl :class="[panel, 'grid grid-cols-[10rem_minmax(0,1fr)] content-start']">
          <template
            v-for="[name, value] in headersFor(message)"
            :key="name"
          >
            <dt class="border-b border-divider px-5 py-3 text-muted select-text">{{ name }}</dt>
            <dd class="border-b border-divider py-3 pr-5 break-all text-primary select-text">{{ value }}</dd>
          </template>
        </dl>
      </TabsContent>

      <TabsContent
        value="attachments"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <ul :class="panel">
          <li
            v-for="file in message.attachments"
            :key="file.name"
            class="flex items-center gap-3 border-b border-divider px-5 py-3"
          >
            <Icon
              name="lucide:file-text"
              class="text-muted"
              aria-hidden="true"
            />
            <span class="flex-1 text-primary select-text">{{ file.name }}</span>
            <span class="text-muted">{{ file.type }}</span>
            <span class="w-20 text-right text-muted tabular-nums">{{ formatBytes(file.size) }}</span>
          </li>
        </ul>
      </TabsContent>

      <TabsContent
        value="links"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <ul :class="panel">
          <li
            v-for="code in message.codes"
            :key="code.value"
            class="flex items-center gap-4 border-b border-divider px-5 py-3"
          >
            <span class="w-24 shrink-0 text-muted">{{ code.primary ? 'Primary code' : 'Code' }}</span>
            <span class="flex-1 font-mono font-semibold tracking-wider text-primary select-all">{{ code.value }}</span>
            <span class="text-muted">{{ code.confidence }} confidence</span>
          </li>
          <li
            v-for="link in message.links"
            :key="link.url"
            class="flex items-center gap-4 border-b border-divider px-5 py-3"
          >
            <span class="w-24 shrink-0 text-muted">{{ link.primary ? `Primary, ${link.kind}` : link.kind }}</span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-primary select-text">{{ link.text }}</span>
              <span class="block truncate text-muted select-text">{{ link.url }}</span>
            </span>
            <span
              v-if="link.status"
              class="shrink-0 tabular-nums"
              :class="link.status >= 400 ? 'font-medium text-warning-background dark:text-warning-foreground' : 'text-muted'"
            >{{ link.status }}</span>
          </li>
        </ul>
      </TabsContent>

      <TabsContent
        value="checks"
        class="mt-2 h-[calc(100%-0.5rem)]"
      >
        <div :class="[panel, 'divide-y divide-divider']">
          <section class="flex items-start gap-3 px-5 py-4">
            <Icon
              :name="message.htmlCheck.failing.length ? 'lucide:triangle-alert' : 'lucide:check'"
              :class="message.htmlCheck.failing.length ? 'text-warning' : 'text-muted'"
              class="mt-0.5"
              aria-hidden="true"
            />
            <div>
              <h2 class="font-medium text-primary">
                HTML <span class="tabular-nums">{{ message.htmlCheck.score }}</span>
              </h2>
              <p class="text-muted">
                {{ message.htmlCheck.failing.length ? `Unsupported in some clients: ${message.htmlCheck.failing.join(', ')}` : 'Supported by every client in the matrix.' }}
              </p>
            </div>
          </section>
          <section class="flex items-start gap-3 px-5 py-4">
            <Icon
              :name="brokenLinks(message).length ? 'lucide:triangle-alert' : 'lucide:check'"
              :class="brokenLinks(message).length ? 'text-warning' : 'text-muted'"
              class="mt-0.5"
              aria-hidden="true"
            />
            <div>
              <h2 class="font-medium text-primary">Links</h2>
              <p class="text-muted">
                {{ brokenLinks(message).length ? `${brokenLinks(message).length} of ${message.links.length} links are broken` : `${message.links.length} links checked, none broken` }}
              </p>
            </div>
          </section>
        </div>
      </TabsContent>
    </div>
  </Tabs>
</template>
