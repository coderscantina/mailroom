<script setup lang="ts">
// The reader. Under 768px it is the second step after the list, with a back action.
// Milestone 04 renders the message with ReaderHeader and the tabs.
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import { EmptyState } from '~/components/ui/empty-state'
import { useI18n } from '~/plugins/i18n'

defineProps<{ message: string | null }>()
const emit = defineEmits<{ back: [] }>()

const { t } = useI18n()
</script>

<template>
  <section
    data-demo="reader"
    :aria-label="t('reader.label')"
    class="flex min-w-0 flex-1 flex-col"
  >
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
    <div class="flex min-h-0 flex-1 flex-col px-6 max-md:px-4">
      <EmptyState
        data-demo="reader-empty"
        :icon="message ? 'lucide:mail-x' : 'lucide:mail-open'"
        class="my-auto border-0 select-none"
        :title="message ? t('reader.missing') : t('reader.empty')"
        :description="message ? t('reader.missingHint') : t('reader.emptyHint')"
      />
    </div>
  </section>
</template>
