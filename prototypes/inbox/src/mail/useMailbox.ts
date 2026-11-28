import { inboxes, messages as seed, SELECTED_ID } from './data'
import type { Message } from './types'

/** `null` is "All inboxes". */
const activeInbox = ref<string | null>(null)
const activeTag = ref<string | null>(null)
const selectedId = ref(SELECTED_ID)
const messages = ref<Message[]>(structuredClone(seed))
/** Under 768px the list and the reader are two steps; the review opens on the reader. */
const step = ref<'list' | 'reader'>('reader')
const drawerOpen = ref(false)

const visible = computed(() =>
  messages.value.filter(
    (message) =>
      (activeInbox.value === null || message.inbox === activeInbox.value) &&
      (activeTag.value === null || message.tags.includes(activeTag.value))
  )
)

const selected = computed(() => messages.value.find((message) => message.id === selectedId.value))

/** The one unread row the review points at: the first unread one that is not selected. */
const demoUnreadId = computed(() => visible.value.find((message) => message.unread && message.id !== selectedId.value)?.id)

const unreadIn = (predicate: (message: Message) => boolean) =>
  messages.value.filter((message) => message.unread && predicate(message)).length

const select = (id: string) => {
  selectedId.value = id
  step.value = 'reader'
  const message = messages.value.find((entry) => entry.id === id)
  if (message) message.unread = false
}

/** Moves the selection through the visible list, as `j` and `k` do. */
const move = (offset: 1 | -1) => {
  const index = visible.value.findIndex((message) => message.id === selectedId.value)
  const next = visible.value[Math.min(Math.max(index + offset, 0), visible.value.length - 1)]
  if (next) select(next.id)
}

const showInbox = (name: string | null) => {
  activeInbox.value = name
  activeTag.value = null
  drawerOpen.value = false
}

const showTag = (name: string) => {
  activeTag.value = name
  activeInbox.value = null
  drawerOpen.value = false
}

/** Shared state for the prototype: one dataset behind the inbox. */
export const useMailbox = () => ({
  inboxes,
  messages,
  visible,
  selected,
  selectedId,
  demoUnreadId,
  activeInbox,
  activeTag,
  step,
  drawerOpen,
  unreadIn,
  select,
  move,
  showInbox,
  showTag,
})
