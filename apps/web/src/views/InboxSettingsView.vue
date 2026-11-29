<script setup lang="ts">
// The settings of one inbox, in place of the list and the reader. The tag rules save on their
// own, apart from the form.
import { ApiError } from '~/api/client'
import Icon from '~/components/Icon.vue'
import RulesEditor from '~/components/rules/RulesEditor.vue'
import InboxSettingsForm from '~/components/settings/InboxSettingsForm.vue'
import SettingsSection from '~/components/settings/SettingsSection.vue'
import { Button } from '~/components/ui/button'
import { EmptyState } from '~/components/ui/empty-state'
import { Spinner } from '~/components/ui/spinner'
import { useInboxSettings } from '~/composables/useInboxSettings'
import { useShell } from '~/composables/useShell'
import { useI18n } from '~/plugins/i18n'

const { t } = useI18n()
const route = useRoute()
const shell = useShell()

const name = computed(() => String(route.params.inbox))
const inbox = useInboxSettings(name)
const missing = computed(() => inbox.error.value instanceof ApiError && inbox.error.value.code === 'not_found')

watchEffect(() => {
  document.title = `${t('settings.documentTitle', { inbox: name.value })} · Mailroom`
})
</script>

<template>
  <section
    data-demo="settings"
    aria-labelledby="settings-heading"
    class="flex min-w-0 flex-1 flex-col"
  >
    <div class="flex h-16 shrink-0 items-center gap-2 px-3 select-none">
      <Button
        variant="ghost"
        size="icon"
        class="text-muted lg:hidden"
        :aria-label="t('shell.openMailboxes')"
        @click="shell.drawerOpen.value = true"
      >
        <Icon name="lucide:menu" />
      </Button>
      <Button
        as-child
        variant="ghost"
        size="icon"
        class="text-muted"
      >
        <RouterLink
          :to="{ name: 'inbox', params: { inbox: name } }"
          data-demo="settings-back"
          :aria-label="t('settings.back', { inbox: name })"
        >
          <Icon name="lucide:arrow-left" />
        </RouterLink>
      </Button>
      <h1
        id="settings-heading"
        class="flex min-w-0 items-baseline gap-2.5 text-lg font-semibold text-primary"
      >
        <span class="shrink-0">{{ t('settings.title') }}</span>
        <span class="truncate font-normal text-muted select-text">{{ name }}</span>
      </h1>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
      <div
        v-if="inbox.data.value"
        class="mx-auto w-full max-w-3xl px-6 pb-6 max-md:px-4"
      >
        <InboxSettingsForm
          :key="inbox.data.value.name"
          :inbox="inbox.data.value"
        />
        <SettingsSection
          id="settings-rules"
          data-demo="settings-rules"
          class="border-t border-hairline"
          :title="t('rules.menu')"
          :description="t('rules.description')"
        >
          <RulesEditor
            :key="inbox.data.value.name"
            :inbox="inbox.data.value.name"
          />
        </SettingsSection>
      </div>
      <div
        v-else-if="inbox.isPending.value"
        class="flex h-full items-center justify-center text-muted"
      >
        <Spinner />
      </div>
      <div
        v-else
        class="flex h-full flex-col px-6 max-md:px-4"
      >
        <EmptyState
          data-demo="settings-missing"
          :icon="missing ? 'lucide:folder-x' : 'lucide:triangle-alert'"
          :tone="missing ? 'empty' : 'error'"
          class="my-auto border-0 select-none"
          :title="missing ? t('settings.missing', { inbox: name }) : t('settings.loadFailed')"
          :description="missing ? t('settings.missingHint') : undefined"
        >
          <Button
            v-if="!missing"
            variant="fill"
            @click="inbox.refetch()"
          >
            {{ t('actions.retry') }}
          </Button>
        </EmptyState>
      </div>
    </div>
  </section>
</template>
