<script setup lang="ts">
// Asks before a delete that takes more than the message in view.
import { Button } from '~/components/ui/button'
import { Dialog, DialogContent, DialogFooter, DialogHeaderCombined } from '~/components/ui/dialog'
import { type PendingConfirm, useConfirm } from '~/composables/useMessageActions'
import { useI18n } from '~/plugins/i18n'

const { t } = useI18n()
const { pending } = useConfirm()

/** The last request, so the dialog keeps its text while it fades out. */
const shown = ref<PendingConfirm | null>(null)
watch(pending, (request) => {
  if (request) shown.value = request
})

const open = computed({
  get: () => pending.value !== null,
  set: (next) => {
    if (!next) pending.value = null
  },
})

const confirm = async () => {
  const request = pending.value
  pending.value = null
  await request?.run()
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent class="sm:max-w-md">
      <div
        data-demo="confirm"
        class="grid gap-4"
      >
        <DialogHeaderCombined
          :title="shown?.title"
          :description="shown?.description"
        />
        <DialogFooter class="gap-2 pt-2">
          <Button
            variant="fill"
            @click="open = false"
          >
            {{ t('actions.cancel') }}
          </Button>
          <Button
            variant="destructive"
            data-demo="confirm-action"
            @click="confirm"
          >
            {{ shown?.confirm }}
          </Button>
        </DialogFooter>
      </div>
    </DialogContent>
  </Dialog>
</template>
