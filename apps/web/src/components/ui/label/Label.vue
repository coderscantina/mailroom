<script setup lang="ts">
// From Holocron apps/web/src/components/ui/label/Label.vue (b606ff3), after Kit.
import { Label, type LabelProps } from 'reka-ui'
import type { HTMLAttributes } from 'vue'

import { cn } from '~/lib/utils'

const props = defineProps<LabelProps & { class?: HTMLAttributes['class'] }>()
</script>

<template>
  <Label
    :for="props.for"
    :class="cn('text-sm font-medium peer-disabled:cursor-not-allowed peer-disabled:opacity-70', props.class)"
  >
    <slot />
  </Label>
</template>
