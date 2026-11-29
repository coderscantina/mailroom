<script setup lang="ts">
// The empty inbox: how to send mail here. Host and port come from the running server's real
// SMTP bind, the username is this inbox's name, and each value and snippet copies on click.
import Icon from '~/components/Icon.vue'
import { smtpTarget } from '~/components/mail/smtp'
import { useCopy } from '~/components/mail/useCopy'
import { Button } from '~/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '~/components/ui/tabs'
import { useInfo } from '~/composables/useInboxes'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ inbox: string }>()

const { t } = useI18n()
const info = useInfo()
const { copied, copy } = useCopy()

const smtp = computed(() => info.data.value?.smtp)
const target = computed(() => smtpTarget(smtp.value?.addr ?? '127.0.0.1:1025'))
const password = 'secret'

const values = computed(() => [
  { key: 'host', label: t('inbox.guide.host'), value: target.value.host },
  { key: 'port', label: t('inbox.guide.port'), value: target.value.port },
  { key: 'username', label: t('inbox.guide.username'), value: props.inbox },
])

const encryption = computed(() => t(`inbox.guide.tls.${smtp.value?.tls ?? 'none'}`))

const snippets = computed(() => {
  const { host, port } = target.value
  const secure = smtp.value?.tls === 'implicit'
  return [
    {
      key: 'laravel',
      label: 'Laravel',
      text: [
        'MAIL_MAILER=smtp',
        `MAIL_HOST=${host}`,
        `MAIL_PORT=${port}`,
        `MAIL_USERNAME=${props.inbox}`,
        `MAIL_PASSWORD=${password}`,
      ].join('\n'),
    },
    {
      key: 'node',
      label: 'Node',
      text: [
        'const transport = nodemailer.createTransport({',
        `  host: '${host}',`,
        `  port: ${port},`,
        `  secure: ${secure},`,
        `  auth: { user: '${props.inbox}', pass: '${password}' },`,
        '})',
      ].join('\n'),
    },
    {
      key: 'generic',
      label: t('inbox.guide.generic'),
      text: [
        `${t('inbox.guide.host')}: ${host}`,
        `${t('inbox.guide.port')}: ${port}`,
        `${t('inbox.guide.username')}: ${props.inbox}`,
        `${t('inbox.guide.password')}: ${t('inbox.guide.anyValue')}`,
        `${t('inbox.guide.encryption')}: ${encryption.value}`,
      ].join('\n'),
    },
  ]
})
</script>

<template>
  <div
    data-demo="inbox-guide"
    class="mx-auto flex w-full max-w-xl flex-col gap-5 px-4 py-10 @md:px-6 @md:py-14 select-text"
  >
    <div class="flex flex-col items-center gap-3 text-center">
      <Icon
        name="lucide:inbox"
        size="36"
        class="text-muted"
        aria-hidden="true"
      />
      <div class="grid gap-1">
        <h2 class="text-base font-medium text-primary">{{ t('inbox.emptyOne', { inbox }) }}</h2>
        <p class="text-balance text-muted">{{ t('inbox.guide.intro') }}</p>
      </div>
    </div>

    <ul class="grid gap-1">
      <li
        v-for="item in values"
        :key="item.key"
        class="flex h-9 items-center gap-3 rounded-control bg-fill pr-1 pl-3"
      >
        <span class="w-20 shrink-0 text-muted">{{ item.label }}</span>
        <span
          class="min-w-0 flex-1 truncate font-mono text-primary"
          :data-value="item.key"
        >{{ item.value }}</span>
        <Button
          variant="ghost"
          size="icon"
          class="size-7 text-muted hover:text-primary"
          :aria-label="t('inbox.guide.copy', { what: item.label })"
          @click="copy(item.key, item.value)"
        >
          <Icon :name="copied === item.key ? 'lucide:check' : 'lucide:copy'" />
        </Button>
      </li>
    </ul>

    <p class="text-muted">{{ smtp?.auth ? t('inbox.guide.authFile') : t('inbox.guide.anyPassword') }}</p>

    <Tabs
      default-value="laravel"
      class="grid gap-1"
    >
      <TabsList
        class="w-fit animate-none!"
        :aria-label="t('inbox.guide.snippets')"
      >
        <TabsTrigger
          v-for="snippet in snippets"
          :key="snippet.key"
          :value="snippet.key"
        >
          {{ snippet.label }}
        </TabsTrigger>
      </TabsList>
      <TabsContent
        v-for="snippet in snippets"
        :key="snippet.key"
        :value="snippet.key"
        class="relative mt-0"
      >
        <pre
          class="overflow-x-auto rounded-control bg-fill py-3 pr-12 pl-3 font-mono text-[0.8125rem] leading-5 text-primary scrollbar-thin"
          :data-snippet="snippet.key"
        ><code>{{ snippet.text }}</code></pre>
        <Button
          variant="ghost"
          size="icon"
          class="absolute top-1.5 right-1.5 size-7 text-muted hover:text-primary"
          :aria-label="t('inbox.guide.copy', { what: snippet.label })"
          @click="copy(snippet.key, snippet.text)"
        >
          <Icon :name="copied === snippet.key ? 'lucide:check' : 'lucide:copy'" />
        </Button>
      </TabsContent>
    </Tabs>
  </div>
</template>
