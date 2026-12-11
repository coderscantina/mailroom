<script setup lang="ts">
// The message list, ported from prototypes/inbox/src/mail/ListPane.vue: the search field in
// scope for the current inbox, rows grouped by day in a virtual list that pages by cursor,
// live insertion that keeps the rows in view where they are, multi-select and bulk actions.
import { useMediaQuery } from '@vueuse/core'
import { useVirtualizer } from '@tanstack/vue-virtual'

import { ApiError, messageUrl } from '~/api/client'
import Icon from '~/components/Icon.vue'
import BulkBar from '~/components/mail/BulkBar.vue'
import InboxActions from '~/components/mail/InboxActions.vue'
import InboxEmpty from '~/components/mail/InboxEmpty.vue'
import MessageMenu from '~/components/mail/MessageMenu.vue'
import MessageRow from '~/components/mail/MessageRow.vue'
import SearchError from '~/components/mail/SearchError.vue'
import { dayLabel } from '~/components/mail/format'
import { Button } from '~/components/ui/button'
import { EmptyState } from '~/components/ui/empty-state'
import { Spinner } from '~/components/ui/spinner'
import { useInfo } from '~/composables/useInboxes'
import { deleteMessages, markRead } from '~/composables/useMessageActions'
import { useMessageList } from '~/composables/useMessages'
import { useNow } from '~/composables/useNow'
import { useShell } from '~/composables/useShell'
import { useShortcut } from '~/composables/useShortcuts'
import { useTagEditor } from '~/composables/useTags'
import type { MessageSummary } from '~/generated'
import type { ComponentPublicInstance } from 'vue'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ inbox: string | null; message: string | null }>()

const { t, dateLocale } = useI18n()
const shell = useShell()
const info = useInfo()
const route = useRoute()
const router = useRouter()
const now = useNow()
const wide = useMediaQuery('(min-width: 768px)')

const search = ref<HTMLInputElement | null>(null)
const draft = ref(typeof route.query.q === 'string' ? route.query.q : '')
const q = ref(draft.value)
let typing: ReturnType<typeof setTimeout> | undefined
watch(draft, (next) => {
  clearTimeout(typing)
  typing = setTimeout(() => (q.value = next), 200)
})
watch(q, (next) => void router.replace({ query: next ? { q: next } : {} }))
// A tag in the sidebar searches by changing the route's query.
watch(
  () => route.query.q,
  (next) => {
    const value = typeof next === 'string' ? next : ''
    if (value === q.value) return
    clearTimeout(typing)
    draft.value = value
    q.value = value
  }
)
onBeforeUnmount(() => clearTimeout(typing))

const { query, scope, messages, total } = useMessageList(() => props.inbox, q)

const scopeLabel = computed(() => props.inbox ?? t('inbox.allScope'))
const smtp = computed(() => info.data.value?.smtp.addr ?? '127.0.0.1:1025')
const queryError = computed(() => {
  const error = query.error.value
  return error instanceof ApiError && error.code === 'invalid_query' ? error : null
})

type Item = { kind: 'day'; key: string; label: string } | { kind: 'row'; key: string; message: MessageSummary }

const words = computed(() => ({ today: t('mail.today'), yesterday: t('mail.yesterday') }))
const items = computed<Item[]>(() => {
  const list: Item[] = []
  let day = ''
  for (const message of messages.value) {
    const label = dayLabel(message.received_at, now.value, dateLocale.value, words.value)
    if (label !== day) list.push({ kind: 'day', key: `day:${label}`, label })
    day = label
    list.push({ kind: 'row', key: message.id, message })
  }
  return list
})

const scroller = ref<HTMLElement | null>(null)
const virtualizer = useVirtualizer(
  computed(() => ({
    count: items.value.length,
    getScrollElement: () => scroller.value,
    estimateSize: (index: number) => (items.value[index]?.kind === 'day' ? 36 : 86),
    getItemKey: (index: number) => items.value[index]?.key ?? index,
    overscan: 8,
  }))
)
/** The rows in view, each with its item. */
const view = computed(() =>
  virtualizer.value.getVirtualItems().flatMap((row) => {
    const item = items.value[row.index]
    return item ? [{ row, item }] : []
  })
)
const measure = (element: Element | ComponentPublicInstance | null) => {
  if (element instanceof Element) virtualizer.value.measureElement(element)
}

watch(view, (visible) => {
  const last = visible.at(-1)?.row
  if (!last || last.index < items.value.length - 10) return
  if (query.hasNextPage.value && !query.isFetchingNextPage.value) void query.fetchNextPage()
})

// A message that arrives while the list is scrolled down must not move the rows in view:
// the first row on screen keeps its place. At the top, new mail slides in above.
let anchor: { id: string; top: number } | null = null
const firstId = computed(() => messages.value[0]?.id)
watch(
  firstId,
  () => {
    const element = scroller.value
    anchor = null
    if (!element || element.scrollTop === 0) return
    const box = element.getBoundingClientRect()
    const first = [...element.querySelectorAll<HTMLElement>('[data-id]')].find(
      (row) => row.getBoundingClientRect().bottom > box.top
    )
    if (first?.dataset.id) anchor = { id: first.dataset.id, top: first.getBoundingClientRect().top }
  },
  { flush: 'pre' }
)
watch(
  firstId,
  () => {
    const element = scroller.value
    if (!element || !anchor) return
    const row = element.querySelector<HTMLElement>(`[data-id="${anchor.id}"]`)
    if (row) element.scrollTop += row.getBoundingClientRect().top - anchor.top
    anchor = null
  },
  { flush: 'post' }
)

/** Messages picked for a bulk action, by id. */
const selected = ref(new Set<string>())
/** On a phone the list moves a cursor; Enter opens the message under it. */
const cursor = ref<string | null>(null)
let rangeStart: string | null = null

watch(scope, () => {
  selected.value = new Set()
  cursor.value = null
})
watch(messages, (list) => {
  const present = new Set(list.map((message) => message.id))
  if ([...selected.value].some((id) => !present.has(id))) {
    selected.value = new Set([...selected.value].filter((id) => present.has(id)))
  }
})

const current = computed(() => props.message ?? cursor.value)

const routeFor = (id: string) =>
  props.inbox
    ? { name: 'inbox-message', params: { inbox: props.inbox, message: id }, query: route.query }
    : { name: 'all-message', params: { message: id }, query: route.query }

const open = (id: string) => {
  cursor.value = id
  void router.push(routeFor(id))
}

const toggle = (id: string) => {
  const next = new Set(selected.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selected.value = next
  rangeStart = id
}

const selectRange = (id: string) => {
  const ids = messages.value.map((message) => message.id)
  const from = ids.indexOf(rangeStart ?? current.value ?? id)
  const to = ids.indexOf(id)
  const [low, high] = from < to ? [from, to] : [to, from]
  selected.value = new Set([...selected.value, ...ids.slice(Math.max(low, 0), high + 1)])
}

const click = (event: MouseEvent, id: string) => {
  if (event.metaKey || event.ctrlKey) return toggle(id)
  if (event.shiftKey) return selectRange(id)
  rangeStart = id
  open(id)
}

const reveal = (id: string) => {
  const index = items.value.findIndex((item) => item.key === id)
  if (index >= 0) virtualizer.value.scrollToIndex(index, { align: 'auto' })
}

const move = (offset: 1 | -1) => {
  const list = messages.value
  if (list.length === 0) return
  const index = list.findIndex((message) => message.id === current.value)
  const next = list[index < 0 ? 0 : Math.min(Math.max(index + offset, 0), list.length - 1)]
  if (!next) return
  reveal(next.id)
  if (wide.value || props.message) open(next.id)
  else cursor.value = next.id
}

/** The messages an action applies to: the selection, else the current message. */
const targets = (): string[] => (selected.value.size > 0 ? [...selected.value] : current.value ? [current.value] : [])

/** Deletes messages. When the open one goes, the next one opens, as in a mail client. */
const removeIds = async (ids: string[]) => {
  if (ids.length === 0) return
  const list = messages.value
  const going = new Set(ids)
  if (props.message && going.has(props.message)) {
    const index = list.findIndex((message) => message.id === props.message)
    const next = list.slice(index + 1).find((message) => !going.has(message.id))
    const previous = list.slice(0, Math.max(index, 0)).reverse().find((message) => !going.has(message.id))
    const after = next ?? previous
    if (after && wide.value) open(after.id)
    else void router.push(props.inbox ? { name: 'inbox', params: { inbox: props.inbox } } : { name: 'all' })
  }
  selected.value = new Set([...selected.value].filter((id) => !ids.includes(id)))
  await deleteMessages(ids)
}

const remove = () => removeIds(targets())

defineExpose({ removeIds })

const toggleRead = async () => {
  const ids = targets()
  const list = messages.value.filter((message) => ids.includes(message.id))
  // Mixed selections become read; an all-read selection becomes unread.
  await markRead(ids, !list.every((message) => message.read))
}

const bulkRead = (read: boolean) => markRead([...selected.value], read)

const tagEditor = useTagEditor()
const editTags = () => {
  const ids = new Set(targets())
  tagEditor.open(messages.value.filter((message) => ids.has(message.id)))
}

/** What a row's menu acts on: the picked messages when the row is one of them, else the row. */
const picked = computed(() => messages.value.filter((message) => selected.value.has(message.id)))
const menuTargets = (message: MessageSummary) => (selected.value.has(message.id) ? picked.value : [message])
const idsOf = (list: MessageSummary[]) => list.map((message) => message.id)
const downloadRaw = (id: string) => window.location.assign(messageUrl(id, 'raw', { download: '1' }))

useShortcut({ keys: '/', description: () => t('shortcuts.search'), handler: () => search.value?.focus() })
useShortcut({ keys: 'escape', description: () => t('shortcuts.clearSearch'), handler: null })
useShortcut({ keys: 'j', description: () => t('shortcuts.next'), handler: () => move(1) })
useShortcut({ keys: 'k', description: () => t('shortcuts.previous'), handler: () => move(-1) })
useShortcut({
  keys: 'enter',
  description: () => t('shortcuts.open'),
  enabled: () => !props.message && cursor.value !== null,
  handler: () => cursor.value && open(cursor.value),
})
useShortcut({
  keys: 'x',
  description: () => t('shortcuts.select'),
  handler: () => current.value && toggle(current.value),
})
useShortcut({
  keys: 'escape',
  description: () => t('shortcuts.clearSelection'),
  enabled: () => selected.value.size > 0,
  handler: () => (selected.value = new Set()),
})
useShortcut({ keys: 'e', description: () => t('shortcuts.delete'), handler: () => void remove() })
useShortcut({ keys: 'delete', description: () => t('shortcuts.delete'), handler: () => void remove() })
useShortcut({ keys: 'u', description: () => t('shortcuts.toggleRead'), handler: () => void toggleRead() })
useShortcut({ keys: 't', description: () => t('tags.shortcut'), handler: editTags })

const leave = () => {
  draft.value = ''
  q.value = ''
  search.value?.blur()
}

/** The first unread row that is not open, for the rating page. */
const demoUnread = computed(() => messages.value.find((message) => !message.read && message.id !== props.message)?.id)
const demoAttr = (id: string) => (id === props.message ? 'row-selected' : id === demoUnread.value ? 'row-unread' : 'row')
</script>

<template>
  <section
    data-demo="list"
    :aria-label="t('inbox.messages')"
    class="@container flex min-h-0 min-w-0 flex-col select-none"
  >
    <h1 class="sr-only">{{ inbox ?? t('shell.allInboxes') }}</h1>
    <div class="flex h-16 shrink-0 items-center gap-2 px-3">
      <Button
        variant="ghost"
        size="icon"
        class="text-muted lg:hidden"
        data-demo="open-drawer"
        :aria-label="t('shell.openMailboxes')"
        @click="shell.drawerOpen.value = true"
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
        <span class="sr-only">{{ t('inbox.searchLabel') }}</span>
        <input
          ref="search"
          v-model="draft"
          type="search"
          data-demo="search"
          :placeholder="t('inbox.search', { scope: scopeLabel })"
          :aria-invalid="queryError ? 'true' : undefined"
          :aria-describedby="queryError ? 'search-error' : undefined"
          class="min-w-0 flex-1 bg-transparent text-primary outline-none placeholder:text-muted"
          @keydown.escape.prevent="leave"
          @keydown.enter="q = draft"
        >
        <kbd class="shrink-0 rounded-sm bg-fill-strong px-1.5 py-0.5 text-2xs">/</kbd>
      </label>
      <InboxActions
        :inbox="inbox"
        :total="total"
      />
    </div>

    <SearchError
      v-if="queryError"
      id="search-error"
      :query="scope.q"
      :error="queryError"
    />
    <BulkBar
      v-if="selected.size > 0"
      :count="selected.size"
      @read="bulkRead(true)"
      @unread="bulkRead(false)"
      @tags="editTags"
      @delete="remove"
      @clear="selected = new Set()"
    />

    <div
      ref="scroller"
      class="min-h-0 flex-1 overflow-y-auto pb-3 scrollbar-thin [overflow-anchor:none]"
    >
      <div
        v-if="query.isPending.value && !queryError"
        class="flex h-full items-center justify-center text-muted"
      >
        <Spinner />
      </div>
      <EmptyState
        v-else-if="query.isError.value && !queryError"
        icon="lucide:triangle-alert"
        tone="error"
        class="mx-3 my-auto border-0"
        :title="t('inbox.loadFailed')"
      />
      <EmptyState
        v-else-if="messages.length === 0 && scope.q && !queryError"
        data-demo="list-empty"
        icon="lucide:search-x"
        class="mx-3 my-auto border-0"
        :title="t('inbox.noMatch')"
        :description="t('inbox.noMatchHint')"
      />
      <InboxEmpty
        v-else-if="messages.length === 0 && !queryError && inbox && !wide"
        :inbox="inbox"
      />
      <EmptyState
        v-else-if="messages.length === 0 && !queryError && inbox"
        data-demo="list-empty"
        icon="lucide:inbox"
        class="mx-3 my-auto border-0"
        :title="t('inbox.emptyOne', { inbox })"
        :description="t('inbox.guide.beside')"
      />
      <EmptyState
        v-else-if="messages.length === 0 && !queryError"
        data-demo="list-empty"
        icon="lucide:inbox"
        class="mx-3 my-auto border-0"
        :title="t('inbox.emptyAll')"
        :description="t('inbox.emptyAllHint', { smtp })"
      />
      <div
        v-else-if="!queryError"
        class="relative w-full"
        :style="{ height: `${virtualizer.getTotalSize()}px` }"
      >
        <div
          v-for="{ row, item } in view"
          :key="String(row.key)"
          :ref="measure"
          :data-index="row.index"
          class="absolute inset-x-0 top-0"
          :style="{ transform: `translateY(${row.start}px)` }"
        >
          <h2
            v-if="item.kind === 'day'"
            class="flex h-9 items-center px-6 pt-2 text-[0.8125rem] text-muted"
          >
            {{ item.label }}
          </h2>
          <div
            v-else
            class="px-2 pb-px"
          >
            <MessageMenu
              :targets="menuTargets(item.message)"
              :picked="selected.has(item.message.id)"
              @read="(read) => markRead(idsOf(menuTargets(item.message)), read)"
              @tags="tagEditor.open(menuTargets(item.message))"
              @pick="toggle(item.message.id)"
              @raw="downloadRaw(item.message.id)"
              @delete="removeIds(idsOf(menuTargets(item.message)))"
            >
              <a
                :href="router.resolve(routeFor(item.message.id)).href"
                :data-id="item.message.id"
                :data-demo="demoAttr(item.message.id)"
                :aria-current="item.message.id === props.message ? 'true' : undefined"
                class="block w-full cursor-pointer rounded-control text-left transition-colors duration-150 ease-butter focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
                :class="[
                  item.message.id === props.message || selected.has(item.message.id) ? 'bg-fill' : 'hover:bg-fill/60 data-[state=open]:bg-fill',
                  item.message.id === cursor && !props.message && 'outline-2 -outline-offset-2 outline-hairline',
                ]"
                @click.prevent="click($event, item.message.id)"
              >
                <MessageRow
                  :message="item.message"
                  :selected="item.message.id === props.message || selected.has(item.message.id)"
                  :checked="selected.has(item.message.id)"
                />
              </a>
            </MessageMenu>
          </div>
        </div>
      </div>
      <div
        v-if="query.isFetchingNextPage.value"
        class="flex justify-center py-3 text-muted"
      >
        <Spinner />
      </div>
    </div>
  </section>
</template>
