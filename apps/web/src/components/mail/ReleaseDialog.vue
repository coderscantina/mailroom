<script setup lang="ts">
// Release: send the open message on to the relay. Recipients default to the envelope's, each
// shows whether the relay's allowlist takes it before anything is sent, and the relay's
// answer stays in the dialog.
import { ApiError } from '~/api/client'
import Icon from '~/components/Icon.vue'
import { allowed, parseRecipients } from '~/components/mail/release'
import { Button } from '~/components/ui/button'
import { Dialog, DialogContent, DialogFooter, DialogHeaderCombined } from '~/components/ui/dialog'
import { Input } from '~/components/ui/input'
import { useInfo } from '~/composables/useInboxes'
import { releaseMessage } from '~/composables/useRelease'
import type { MessageDetail } from '~/generated'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ message: MessageDetail }>()
const open = defineModel<boolean>('open', { required: true })

const { t } = useI18n()
const info = useInfo()
const relay = computed(() => info.data.value?.relay ?? null)

const to = ref('')
const from = ref('')
const prefix = ref('')
const sending = ref(false)
const outcome = ref<{ ok: boolean; title: string; detail: string } | null>(null)

const defaults = () => {
  const envelope = props.message.envelope.rcpt_to
  return envelope.length > 0 ? envelope : props.message.to.map((address) => address.address)
}

watch(open, (next) => {
  if (!next) return
  to.value = defaults().join(', ')
  from.value = ''
  prefix.value = ''
  outcome.value = null
})

const recipients = computed(() =>
  parseRecipients(to.value).map((address) => ({ address, allowed: allowed(relay.value?.allowed_recipients ?? [], address) }))
)
const blocked = computed(() => recipients.value.some((recipient) => !recipient.allowed))
const canSend = computed(() => relay.value !== null && recipients.value.length > 0 && !blocked.value && !sending.value)

const send = async () => {
  if (!canSend.value) return
  sending.value = true
  outcome.value = null
  try {
    const release = await releaseMessage(props.message.id, {
      to: recipients.value.map((recipient) => recipient.address),
      ...(from.value.trim() ? { from: from.value.trim() } : {}),
      ...(prefix.value.trim() ? { subject_prefix: prefix.value.trim() } : {}),
    })
    outcome.value = { ok: true, title: t('release.sent'), detail: t('release.reply', { reply: release.reply }) }
  } catch (failure) {
    const reply = failure instanceof ApiError ? failure.body.error.details?.reply : undefined
    outcome.value = {
      ok: false,
      title: t('release.failed'),
      detail: typeof reply === 'string' ? t('release.reply', { reply }) : failure instanceof Error ? failure.message : String(failure),
    }
  } finally {
    sending.value = false
  }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="sm:max-w-lg"
      submit-shortcut
      @submit="send"
    >
      <form
        data-demo="release-dialog"
        class="grid gap-4"
        @submit.prevent="send"
      >
        <DialogHeaderCombined
          :title="t('release.title')"
          :description="relay ? t('release.description', { relay: `${relay.host}:${relay.port}` }) : undefined"
        />
        <div class="grid gap-1.5">
          <label
            for="release-to"
            class="font-medium text-primary"
          >{{ t('release.to') }}</label>
          <Input
            id="release-to"
            v-model="to"
            data-demo="release-to"
            spellcheck="false"
            autocomplete="off"
            :aria-invalid="blocked ? 'true' : undefined"
            aria-describedby="release-to-hint"
          />
          <p
            id="release-to-hint"
            class="text-muted"
          >
            {{ t('release.toHint') }}
            {{ relay && relay.allowed_recipients.length > 0 ? t('release.allowlist', { patterns: relay.allowed_recipients.join(', ') }) : t('release.noneAllowed') }}
          </p>
          <ul
            v-if="recipients.length > 0"
            data-demo="release-recipients"
            class="flex flex-wrap gap-1.5 pt-0.5"
          >
            <li
              v-for="recipient in recipients"
              :key="recipient.address"
              :data-allowed="recipient.allowed"
              class="flex h-7 max-w-full items-center gap-1.5 rounded-md bg-fill px-2"
              :class="recipient.allowed ? 'text-foreground' : 'bg-destructive-background/20 text-destructive'"
            >
              <Icon
                :name="recipient.allowed ? 'lucide:check' : 'lucide:ban'"
                size="14"
                :class="recipient.allowed && 'text-muted'"
                aria-hidden="true"
              />
              <span class="truncate select-text">{{ recipient.address }}</span>
              <span class="sr-only">{{ recipient.allowed ? t('release.allowed') : t('release.blocked') }}</span>
            </li>
          </ul>
          <p
            v-else
            class="text-warning-background dark:text-warning-foreground"
          >
            {{ t('release.noRecipients') }}
          </p>
        </div>
        <div class="grid gap-3 sm:grid-cols-2">
          <div class="grid min-w-0 gap-1.5">
            <label
              for="release-from"
              class="font-medium text-primary"
            >{{ t('release.from') }}</label>
            <Input
              id="release-from"
              v-model="from"
              spellcheck="false"
              autocomplete="off"
              :placeholder="relay?.from ?? t('release.fromPlaceholder')"
            />
          </div>
          <div class="grid min-w-0 gap-1.5">
            <label
              for="release-prefix"
              class="font-medium text-primary"
            >{{ t('release.subjectPrefix') }}</label>
            <Input
              id="release-prefix"
              v-model="prefix"
              autocomplete="off"
              :placeholder="relay?.subject_prefix ?? t('release.prefixPlaceholder')"
            />
          </div>
        </div>
        <div
          v-if="outcome"
          data-demo="release-outcome"
          :data-ok="outcome.ok"
          role="status"
          class="flex gap-2.5 rounded-control px-3 py-2.5"
          :class="outcome.ok ? 'bg-fill' : 'bg-destructive-background/20'"
        >
          <Icon
            :name="outcome.ok ? 'lucide:circle-check' : 'lucide:circle-x'"
            size="16"
            class="mt-0.5 shrink-0"
            :class="outcome.ok ? 'text-muted' : 'text-destructive'"
            aria-hidden="true"
          />
          <div class="grid min-w-0 gap-0.5">
            <p
              class="font-medium"
              :class="outcome.ok ? 'text-primary' : 'text-destructive'"
            >
              {{ outcome.title }}
            </p>
            <p class="font-mono text-xs break-words text-foreground select-text">{{ outcome.detail }}</p>
          </div>
        </div>
        <DialogFooter class="gap-2 pt-2">
          <Button
            type="button"
            variant="fill"
            @click="open = false"
          >
            {{ outcome?.ok ? t('release.done') : t('actions.cancel') }}
          </Button>
          <Button
            type="submit"
            variant="primary"
            data-demo="release-send"
            :loading="sending"
            :disabled="!canSend"
          >
            <Icon name="lucide:send" />
            {{ t('release.send') }}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>
</template>
