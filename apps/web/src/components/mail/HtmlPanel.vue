<script setup lang="ts">
// The HTML body in a sandboxed frame: no scripts, no same-origin access, and remote images
// only after the reader asks. The frame can show the mail at desktop or phone width.
import { messageUrl } from '~/api/client'
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import { segmentedItem, segmentedTrack } from '~/components/ui/segmented'
import type { MessageDetail } from '~/generated'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ message: MessageDetail }>()

const { t } = useI18n()

/** An image, a background or a stylesheet image from the network. */
const REMOTE = /\b(?:src|background)\s*=\s*["']?\s*https?:|url\(\s*["']?\s*https?:/i

const width = ref<'desktop' | 'phone'>('desktop')
const remote = ref(false)
watch(
  () => props.message.id,
  () => (remote.value = false)
)

const hasRemote = computed(() => REMOTE.test(props.message.html ?? ''))
const src = computed(() => messageUrl(props.message.id, 'html', remote.value ? { remote: '1' } : {}))
const widths = [
  { id: 'desktop', icon: 'lucide:monitor', label: 'reader.desktop' },
  { id: 'phone', icon: 'lucide:smartphone', label: 'reader.phone' },
] as const
</script>

<template>
  <div class="flex h-full flex-col gap-2">
    <div class="flex shrink-0 flex-wrap items-center gap-2 select-none">
      <div
        role="radiogroup"
        data-demo="html-width"
        :aria-label="t('reader.width')"
        :class="[segmentedTrack, 'max-sm:hidden']"
      >
        <button
          v-for="option in widths"
          :key="option.id"
          type="button"
          role="radio"
          :aria-checked="width === option.id"
          :class="segmentedItem()"
          @click="width = option.id"
        >
          <Icon
            :name="option.icon"
            size="15"
            aria-hidden="true"
          />
          {{ t(option.label) }}
        </button>
      </div>
      <span
        v-if="hasRemote && !remote"
        class="ml-auto flex items-center gap-2 text-muted"
      >
        <span class="max-sm:sr-only">{{ t('reader.remoteBlocked') }}</span>
        <Button
          variant="fill"
          size="sm"
          data-demo="remote-images"
          @click="remote = true"
        >
          <Icon name="lucide:image" />
          {{ t('reader.remoteImages') }}
        </Button>
      </span>
    </div>
    <div class="flex min-h-0 flex-1 justify-center overflow-hidden rounded-panel border border-hairline bg-white">
      <iframe
        :key="src"
        :src="src"
        sandbox="allow-popups allow-popups-to-escape-sandbox"
        referrerpolicy="no-referrer"
        data-demo="html-frame"
        :title="t('reader.htmlTitle', { subject: message.subject })"
        class="block h-full transition-[width] duration-200 ease-butter motion-reduce:transition-none"
        :class="width === 'phone' ? 'w-[390px] max-w-full border-x border-gray-200 max-sm:w-full max-sm:border-x-0' : 'w-full'"
      />
    </div>
  </div>
</template>
