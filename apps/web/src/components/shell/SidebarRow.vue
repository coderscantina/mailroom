<script setup lang="ts">
// After Holocron's AppNavLink: active is the strongest text on the nav tint, hover only tints.
import type { RouteLocationRaw } from 'vue-router'

import Icon from '~/components/Icon.vue'
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '~/components/ui/tooltip'
import { useI18n } from '~/plugins/i18n'

defineProps<{
  label: string
  icon: string
  to: RouteLocationRaw
  active?: boolean
  unread?: number
  /** A plain count in muted ink, such as the messages a tag is on. */
  count?: number
  /** Set when the inbox needs attention, such as chaos being on. Shown as a warning icon. */
  attention?: string
}>()

defineEmits<{ navigate: [] }>()

const { t } = useI18n()
</script>

<template>
  <RouterLink
    :to="to"
    class="group/nav flex h-shell-nav w-full cursor-pointer items-center gap-3 rounded-control px-3 text-left text-sm font-medium text-sidebar-muted transition-colors duration-150 ease-butter hover:bg-fill focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
    :class="active && 'bg-nav-active! text-nav-active-foreground!'"
    :aria-current="active ? 'page' : undefined"
    @click="$emit('navigate')"
  >
    <Icon
      :name="icon"
      size="16"
      class="shrink-0 opacity-75 group-hover/nav:opacity-100"
      :class="active && 'opacity-100'"
      aria-hidden="true"
    />
    <span class="min-w-0 flex-1 truncate">{{ label }}<span
      v-if="attention"
      class="sr-only"
    >, {{ attention }}</span></span>
    <TooltipProvider
      v-if="attention"
      :delay-duration="200"
    >
      <Tooltip>
        <TooltipTrigger as-child>
          <span
            data-demo="chaos-marker"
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
    ><span data-unread>{{ unread }}</span><span class="sr-only"> {{ t('shell.unreadSuffix') }}</span></span>
    <span
      v-else-if="count"
      class="min-w-5 shrink-0 text-right text-muted tabular-nums"
    >{{ count }}</span>
  </RouterLink>
</template>
