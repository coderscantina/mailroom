<script setup lang="ts">
// The tags under the inboxes: those of the current inbox, or of every inbox, with how many
// messages carry each. A tag narrows the list to its mail with a `tag:` search.
import SidebarRow from '~/components/shell/SidebarRow.vue'
import { useTags } from '~/composables/useTags'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ inbox: string | null }>()
const emit = defineEmits<{ navigate: [] }>()

const { t } = useI18n()
const route = useRoute()
const tags = useTags(() => props.inbox)

const items = computed(() => tags.data.value?.items ?? [])
const query = computed(() => (typeof route.query.q === 'string' ? route.query.q.trim() : ''))

const target = (tag: string) => {
  const q = { q: `tag:${tag}` }
  return props.inbox ? { name: 'inbox', params: { inbox: props.inbox }, query: q } : { name: 'all', query: q }
}
</script>

<template>
  <div
    v-if="items.length > 0"
    data-demo="sidebar-tags"
    class="flex flex-col gap-shell-gap"
  >
    <h2 class="truncate px-2.5 pb-1.5 text-[0.8125rem] leading-5 text-muted">{{ t('tags.section') }}</h2>
    <SidebarRow
      v-for="tag in items"
      :key="tag.name"
      :label="tag.name"
      icon="lucide:tag"
      :to="target(tag.name)"
      :active="query === `tag:${tag.name}`"
      :count="tag.count"
      :data-tag="tag.name"
      @navigate="emit('navigate')"
    />
  </div>
</template>
