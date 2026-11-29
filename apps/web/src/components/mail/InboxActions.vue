<script setup lang="ts">
// The list's inbox menu: mark all read, delete all, the inbox's settings and tag rules, delete the inbox.
import Icon from '~/components/Icon.vue'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '~/components/ui/dropdown-menu'
import { useInboxActions } from '~/composables/useInboxActions'
import { useRulesDialog } from '~/composables/useRules'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ inbox: string | null; total: number }>()

const { t } = useI18n()
const actions = useInboxActions(() => props.inbox)
const rules = useRulesDialog()
</script>

<template>
  <DropdownMenu>
    <DropdownMenuTrigger
      data-demo="inbox-actions"
      class="grid size-9 shrink-0 cursor-pointer place-items-center rounded-control text-muted transition-colors duration-150 ease-butter hover:bg-fill hover:text-primary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring data-[state=open]:bg-fill"
      :aria-label="t('inbox.actions')"
    >
      <Icon
        name="lucide:ellipsis"
        size="18"
      />
    </DropdownMenuTrigger>
    <DropdownMenuContent
      align="end"
      class="w-56"
    >
      <DropdownMenuItem
        :disabled="actions.counts.value.unread === 0"
        @select="actions.markAllRead"
      >
        <Icon name="lucide:mail-check" />
        {{ t('inbox.markAllRead') }}
      </DropdownMenuItem>
      <DropdownMenuItem
        :disabled="total === 0 && actions.counts.value.total === 0"
        @select="actions.deleteAll"
      >
        <Icon name="lucide:trash-2" />
        {{ t('inbox.deleteAll') }}
      </DropdownMenuItem>
      <template v-if="inbox">
        <DropdownMenuSeparator />
        <DropdownMenuItem
          data-demo="settings-link"
          @select="actions.openSettings"
        >
          <Icon name="lucide:settings" />
          {{ t('settings.open') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          data-demo="tag-rules"
          @select="rules.open(inbox)"
        >
          <Icon name="lucide:tags" />
          {{ t('rules.menu') }}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem @select="actions.deleteInbox">
          <Icon name="lucide:folder-x" />
          {{ t('inbox.deleteInbox') }}
        </DropdownMenuItem>
      </template>
    </DropdownMenuContent>
  </DropdownMenu>
</template>
