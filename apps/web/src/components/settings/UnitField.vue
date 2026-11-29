<script setup lang="ts">
// A short whole-number field with its unit inside, at the right edge.
import { Input } from '~/components/ui/input'

defineProps<{
  id: string
  unit: string
  /** The longest number the field takes, in digits. */
  digits: number
  disabled?: boolean
  invalid?: boolean
  label?: string
  describedBy?: string
}>()

const model = defineModel<string>({ required: true })
</script>

<template>
  <div class="relative">
    <Input
      :id="id"
      v-model="model"
      type="text"
      inputmode="numeric"
      autocomplete="off"
      :maxlength="digits"
      :disabled="disabled"
      :aria-label="label"
      :aria-invalid="invalid ? 'true' : undefined"
      :aria-describedby="describedBy"
      class="pr-[calc(var(--unit)*1ch+1.5rem)] text-right tabular-nums"
      :style="{ '--unit': unit.length }"
    />
    <span
      class="pointer-events-none absolute inset-y-0 right-3 flex items-center text-muted select-none"
      :class="disabled && 'opacity-50'"
      aria-hidden="true"
    >{{ unit }}</span>
  </div>
</template>
