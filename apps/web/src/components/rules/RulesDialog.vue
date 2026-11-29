<script setup lang="ts">
// The tag rules editor in a dialog, opened from the inbox menu.
import RulesEditor from '~/components/rules/RulesEditor.vue'
import { Dialog, DialogContent, DialogHeaderCombined } from '~/components/ui/dialog'
import { useRulesDialog } from '~/composables/useRules'
import { useI18n } from '~/plugins/i18n'

const { t } = useI18n()
const dialog = useRulesDialog()

/** The last inbox, so the dialog keeps its content while it fades out. */
const shown = ref<string | null>(null)
watch(dialog.inbox, (inbox) => {
  if (inbox) shown.value = inbox
})

const open = computed({
  get: () => dialog.inbox.value !== null,
  set: (next) => {
    if (!next) dialog.inbox.value = null
  },
})
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent class="sm:max-w-2xl">
      <div
        data-demo="rules-dialog"
        class="grid gap-5"
      >
        <DialogHeaderCombined
          :title="t('rules.title', { inbox: shown ?? '' })"
          :description="t('rules.description')"
        />
        <RulesEditor
          v-if="shown"
          :key="shown"
          :inbox="shown"
        />
      </div>
    </DialogContent>
  </Dialog>
</template>
