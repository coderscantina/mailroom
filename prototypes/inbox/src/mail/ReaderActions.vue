<script setup lang="ts">
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '~/components/ui/tooltip'

const actions = [
  { icon: 'lucide:forward', label: 'Release to a real address' },
  { icon: 'lucide:file-code-2', label: 'Download raw .eml' },
  { icon: 'lucide:trash-2', label: 'Delete', key: 'E' },
]
</script>

<template>
  <TooltipProvider :delay-duration="300">
    <div class="flex shrink-0 items-center gap-0.5">
      <Tooltip
        v-for="action in actions"
        :key="action.icon"
      >
        <TooltipTrigger as-child>
          <Button
            variant="ghost"
            size="icon"
            class="text-muted hover:text-primary"
            :aria-label="action.label"
          >
            <Icon :name="action.icon" />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="bottom">
          {{ action.label }}
          <kbd
            v-if="action.key"
            class="ml-1.5 rounded-sm bg-fill-strong px-1 text-2xs"
          >{{ action.key }}</kbd>
        </TooltipContent>
      </Tooltip>
    </div>
  </TooltipProvider>
</template>
