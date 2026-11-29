<script setup lang="ts">
// The settings of one inbox: retention caps, plus-address tags and the chaos triggers. One
// form, saved as a whole.
import Icon from '~/components/Icon.vue'
import SettingsSection from '~/components/settings/SettingsSection.vue'
import UnitField from '~/components/settings/UnitField.vue'
import { Button } from '~/components/ui/button'
import { Label } from '~/components/ui/label'
import { Switch } from '~/components/ui/switch'
import { useSaveInboxSettings } from '~/composables/useInboxSettings'
import type { Inbox } from '~/generated'
import { type MessageKey, useI18n } from '~/plugins/i18n'

import { chaosOn, type FieldError, type FieldName, toForm, toPatch, triggerCommands, triggerNames, validate } from './form'

const props = defineProps<{ inbox: Inbox }>()

const { t } = useI18n()
const save = useSaveInboxSettings(() => props.inbox.name)

const form = ref(toForm(props.inbox.settings))
const stored = computed(() => JSON.stringify(toForm(props.inbox.settings)))
const dirty = computed(() => JSON.stringify(form.value) !== stored.value)
/** Errors show once a save was tried, then follow the typing. */
const checked = ref(false)
const errors = computed(() => (checked.value ? validate(form.value) : {}))
const saved = ref(false)

// A change from elsewhere replaces the form unless it holds unsaved edits.
watch(stored, (now, before) => {
  if (JSON.stringify(form.value) === before) form.value = toForm(props.inbox.settings)
})
watch(form, () => (saved.value = false), { deep: true })

const errorKeys = {
  atLeastOne: 'settings.errors.atLeastOne',
  code: 'settings.errors.code',
  rate: 'settings.errors.rate',
} as const satisfies Record<FieldError, MessageKey>

/** The first error among `fields`, as text. */
const errorOf = (...fields: FieldName[]): string | null => {
  const found = fields.map((field) => errors.value[field]).find((error) => error !== undefined)
  return found ? t(errorKeys[found]) : null
}

const caps = [
  { name: 'maxMessages', label: 'settings.retention.maxMessages', unit: 'settings.retention.messages', digits: 7 },
  { name: 'maxAgeHours', label: 'settings.retention.maxAge', unit: 'settings.retention.hours', digits: 5 },
] as const satisfies readonly { name: FieldName; label: MessageKey; unit: MessageKey; digits: number }[]

const submit = async () => {
  checked.value = true
  if (Object.keys(validate(form.value)).length > 0) return
  const updated = await save.mutateAsync(toPatch(form.value))
  form.value = toForm(updated.settings)
  checked.value = false
  await nextTick()
  saved.value = true
}
</script>

<template>
  <form
    data-demo="settings-form"
    class="divide-y divide-hairline"
    novalidate
    @submit.prevent="submit().catch(() => {})"
  >
    <SettingsSection
      id="settings-retention"
      data-demo="settings-retention"
      :title="t('settings.retention.title')"
      :description="t('settings.retention.description')"
    >
      <template
        v-for="cap in caps"
        :key="cap.name"
      >
        <div class="grid grid-cols-[minmax(0,1fr)_11rem] items-center gap-x-3">
          <div class="flex min-w-0 items-center gap-3 select-none">
            <Switch
              :id="`${cap.name}-on`"
              v-model="form[cap.name].on"
            />
            <Label :for="`${cap.name}-on`">{{ t(cap.label) }}</Label>
          </div>
          <UnitField
            :id="cap.name"
            v-model="form[cap.name].value"
            :unit="t(cap.unit)"
            :digits="cap.digits"
            :disabled="!form[cap.name].on"
            :label="t(cap.label)"
            :invalid="errorOf(cap.name) !== null"
            :described-by="errorOf(cap.name) ? `${cap.name}-error` : undefined"
          />
        </div>
        <p
          v-if="errorOf(cap.name)"
          :id="`${cap.name}-error`"
          class="-mt-1 text-right text-destructive-foreground dark:text-destructive"
        >
          {{ errorOf(cap.name) }}
        </p>
      </template>
    </SettingsSection>

    <SettingsSection
      id="settings-tags"
      data-demo="settings-tags"
      :title="t('settings.tags.title')"
      :description="t('settings.tags.description')"
    >
      <div class="flex min-h-9 items-center gap-3 select-none">
        <Switch
          id="plus-address-tags"
          v-model="form.plusAddressTags"
        />
        <Label for="plus-address-tags">{{ t('settings.tags.plusAddress') }}</Label>
      </div>
    </SettingsSection>

    <SettingsSection
      id="settings-chaos"
      data-demo="settings-chaos"
      :title="t('settings.chaos.title')"
      :description="inbox.name === 'default' ? t('settings.chaos.descriptionDefault') : t('settings.chaos.description', { inbox: inbox.name })"
    >
      <div
        class="grid grid-cols-[minmax(0,1fr)_5rem_6rem] items-center gap-x-3 gap-y-3"
        role="group"
        aria-labelledby="settings-chaos-title"
      >
        <span class="text-muted select-none">{{ t('settings.chaos.command') }}</span>
        <span class="text-muted select-none">{{ t('settings.chaos.code') }}</span>
        <span class="text-muted select-none">{{ t('settings.chaos.rate') }}</span>
        <template
          v-for="name in triggerNames"
          :key="name"
        >
          <div class="flex min-w-0 items-center gap-3 select-none">
            <Switch
              :id="`chaos-${name}`"
              v-model="form.chaos[name].on"
              :data-demo="`chaos-${name}`"
            />
            <Label :for="`chaos-${name}`">{{ triggerCommands[name] }}</Label>
          </div>
          <UnitField
            :id="`chaos-${name}-code`"
            v-model="form.chaos[name].code"
            unit=""
            :digits="3"
            :disabled="!form.chaos[name].on"
            :label="t('settings.chaos.codeOf', { command: triggerCommands[name] })"
            :invalid="errors[`${name}.code`] !== undefined"
            :described-by="errorOf(`${name}.code`, `${name}.rate`) ? `chaos-${name}-error` : undefined"
          />
          <UnitField
            :id="`chaos-${name}-rate`"
            v-model="form.chaos[name].rate"
            unit="%"
            :digits="3"
            :disabled="!form.chaos[name].on"
            :label="t('settings.chaos.rateOf', { command: triggerCommands[name] })"
            :invalid="errors[`${name}.rate`] !== undefined"
            :described-by="errorOf(`${name}.code`, `${name}.rate`) ? `chaos-${name}-error` : undefined"
          />
          <p
            v-if="errorOf(`${name}.code`, `${name}.rate`)"
            :id="`chaos-${name}-error`"
            class="col-span-full -mt-2 text-right text-destructive-foreground dark:text-destructive"
          >
            {{ errorOf(`${name}.code`, `${name}.rate`) }}
          </p>
        </template>
      </div>
      <p
        v-if="chaosOn(form)"
        data-demo="chaos-notice"
        class="mt-1 flex items-start gap-2.5 rounded-control border border-warning/30 bg-warning/8 px-3 py-2.5 text-primary"
      >
        <Icon
          name="lucide:zap"
          size="16"
          class="mt-0.5 shrink-0 text-warning dark:text-warning-foreground"
          aria-hidden="true"
        />
        {{ t('settings.chaos.on') }}
      </p>
    </SettingsSection>

    <div class="@container py-6">
      <div class="grid @2xl:grid-cols-[minmax(0,15rem)_minmax(0,1fr)] @2xl:gap-10">
        <div class="max-@2xl:hidden" />
        <div class="flex min-h-9 flex-wrap items-center gap-3 select-none">
          <Button
            type="submit"
            variant="accent"
            size="control"
            data-demo="settings-save"
            :disabled="!dirty"
            :loading="save.isPending.value"
          >
            {{ t('settings.save') }}
          </Button>
          <p
            role="status"
            :class="save.isError.value ? 'text-destructive-foreground dark:text-destructive' : 'text-muted'"
          >
            <template v-if="save.isError.value">{{ t('settings.saveFailed') }}</template>
            <template v-else-if="saved">{{ t('settings.saved') }}</template>
          </p>
        </div>
      </div>
    </div>
  </form>
</template>
