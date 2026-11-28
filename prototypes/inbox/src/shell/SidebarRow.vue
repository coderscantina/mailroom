<script setup lang="ts">
// After Holocron's AppNavLink: active is the strongest text on the nav tint, hover only tints.
import Icon from '~/components/Icon.vue'
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '~/components/ui/tooltip'

const props = defineProps<{
  label: string
  icon: string
  active?: boolean
  unread?: number
  /** Set when the inbox needs attention, e.g. chaos is on. Shown as a warning icon. */
  attention?: string
}>()

defineEmits<{ select: [] }>()

const accessibleName = computed(() =>
  [props.label, props.attention, props.unread ? `${props.unread} unread` : null].filter(Boolean).join(', ')
)
</script>

<template>
  <button
    type="button"
    class="group/nav flex h-shell-nav w-full cursor-pointer items-center gap-3 rounded-control px-3 text-left text-sm font-medium text-sidebar-muted transition-colors duration-150 ease-butter hover:bg-fill"
    :class="active && 'bg-nav-active! text-nav-active-foreground!'"
    :aria-current="active ? 'page' : undefined"
    :aria-label="accessibleName"
    @click="$emit('select')"
  >
    <Icon
      :name="icon"
      size="16"
      class="shrink-0 opacity-75 group-hover/nav:opacity-100"
      :class="active && 'opacity-100'"
      aria-hidden="true"
    />
    <span class="min-w-0 flex-1 truncate">{{ label }}</span>
    <TooltipProvider
      v-if="attention"
      :delay-duration="200"
    >
      <Tooltip>
        <TooltipTrigger as-child>
          <span
            class="grid size-6 shrink-0 place-items-center rounded-md bg-warning-background/15 text-warning-background dark:bg-warning-background/40 dark:text-warning-foreground"
            aria-hidden="true"
          >
            <Icon
              name="lucide:zap"
              size="13"
            />
          </span>
        </TooltipTrigger>
        <TooltipContent side="right">
          {{ attention }}
        </TooltipContent>
      </Tooltip>
    </TooltipProvider>
    <span
      v-if="unread"
      class="min-w-5 shrink-0 text-right tabular-nums"
      :class="active ? 'text-nav-active-foreground' : 'text-sidebar-foreground'"
      aria-hidden="true"
    >
      {{ unread }}
    </span>
  </button>
</template>
