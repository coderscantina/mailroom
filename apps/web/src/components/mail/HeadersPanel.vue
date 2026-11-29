<script setup lang="ts">
// The envelope and what the SMTP session knew, then every header in order.
import type { MessageDetail } from '~/generated'
import { type MessageKey, useI18n } from '~/plugins/i18n'

const props = defineProps<{ message: MessageDetail }>()

const { t } = useI18n()

const session = computed(() => {
  const message = props.message
  const rows: [MessageKey, string | null][] = [
    ['reader.envelopeFrom', message.envelope.mail_from || null],
    ['reader.envelopeTo', message.envelope.rcpt_to.join(', ') || null],
    ['reader.smtpUser', message.smtp_username],
    ['reader.client', message.client_addr],
    ['reader.helo', message.helo],
    ['reader.parseError', message.parse_error],
  ]
  return rows.flatMap(([label, value]) => (value ? [{ label: t(label), value }] : []))
})
</script>

<template>
  <div data-demo="headers">
    <dl
      v-if="session.length"
      class="grid grid-cols-[10rem_minmax(0,1fr)] content-start border-b border-hairline bg-fill/50 max-sm:grid-cols-1"
    >
      <template
        v-for="row in session"
        :key="row.label"
      >
        <dt class="px-5 pt-3 text-muted sm:py-3">{{ row.label }}</dt>
        <dd class="px-5 pb-3 break-all text-primary select-text sm:py-3 sm:pl-0">{{ row.value }}</dd>
      </template>
    </dl>
    <dl class="grid grid-cols-[10rem_minmax(0,1fr)] content-start max-sm:grid-cols-1">
      <template
        v-for="(header, index) in message.headers"
        :key="index"
      >
        <dt class="border-divider px-5 pt-3 text-muted select-text sm:border-b sm:py-3">{{ header.name }}</dt>
        <dd class="border-b border-divider px-5 pb-3 break-all text-primary select-text sm:py-3 sm:pl-0">{{ header.value }}</dd>
      </template>
    </dl>
  </div>
</template>
