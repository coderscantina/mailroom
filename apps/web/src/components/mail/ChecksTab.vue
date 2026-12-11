<script setup lang="ts">
// The reader's Checks tab (docs/design.md, Healthy is quiet): the HTML score with the
// features some clients lack, by feature or by client, then the link check. Opening the tab
// reads the cached results only; the link check runs when the reader clicks its button.
import Icon from '~/components/Icon.vue'
import { featureUrl, firstNames, statusChain } from '~/components/mail/checks'
import { formatWhen } from '~/components/mail/format'
import { Button } from '~/components/ui/button'
import { segmentedItem, segmentedTrack } from '~/components/ui/segmented'
import { Spinner } from '~/components/ui/spinner'
import { useHtmlCheck, useLinkCheck, useRunLinkCheck } from '~/composables/useChecks'
import { useNow } from '~/composables/useNow'
import type { HtmlIssue, LinkCheck, MessageDetail } from '~/generated'
import { useI18n } from '~/plugins/i18n'

const props = defineProps<{ message: MessageDetail }>()

const { t, dateLocale } = useI18n()
const now = useNow()

const html = useHtmlCheck(() => props.message.id, () => props.message.has_html)
const links = useLinkCheck(() => props.message.id, () => props.message.links.length > 0)
const run = useRunLinkCheck()

const view = ref<'feature' | 'client'>('feature')
const views = [
  { id: 'feature', label: 'checks.byFeature' },
  { id: 'client', label: 'checks.byClient' },
] as const

/** Issues whose full client list the reader opened. */
const expanded = ref(new Set<string>())
watch(
  () => props.message.id,
  () => {
    expanded.value = new Set()
    run.reset()
  }
)

const issueKey = (issue: HtmlIssue) => `${issue.feature}:${issue.severity}`
const clientList = (issue: HtmlIssue) => {
  if (expanded.value.has(issueKey(issue))) return { shown: issue.clients, more: 0 }
  return firstNames(issue.clients, 3)
}
const expand = (issue: HtmlIssue) => (expanded.value = new Set([...expanded.value, issueKey(issue)]))

const titles = computed(() => new Map((html.data.value?.issues ?? []).map((issue) => [issue.feature, issue.title])))
const titled = (features: string[]) => features.map((feature) => titles.value.get(feature) ?? feature).join(', ')
const failingClients = computed(() => (html.data.value?.clients ?? []).filter((client) => client.score < 100))
const fineClients = computed(() => (html.data.value?.clients.length ?? 0) - failingClients.value.length)

const checked = computed(() => (links.data.value?.checked_at ? links.data.value : null))
const skipped = computed(() => checked.value?.items.filter((item) => item.skipped).length ?? 0)
const broken = computed(() => checked.value?.items.filter((item) => !item.ok && !item.skipped).length ?? 0)
const words = computed(() => ({ today: t('mail.today'), yesterday: t('mail.yesterday') }))
const status = (item: LinkCheck) => {
  if (item.skipped) return t('checks.skippedOneTime')
  const chain = statusChain(item)
  const error = item.error ? t(`checks.errors.${item.error}`) : null
  return [chain, error].filter(Boolean).join(' ')
}

// Color only where the check failed (docs/design.md, Healthy is quiet).
const warningInk = 'font-medium text-warning-background dark:text-warning-foreground'
const row = 'flex gap-3 border-t border-divider py-3'
</script>

<template>
  <div
    data-demo="checks"
    class="@container flex flex-col"
  >
    <section
      data-demo="html-check"
      class="px-5 py-4 max-sm:px-4"
      :aria-label="t('checks.html')"
    >
      <div class="flex flex-wrap items-center gap-x-3 gap-y-2 pb-3">
        <h3 class="font-medium text-primary">{{ t('checks.html') }}</h3>
        <template v-if="html.data.value">
          <span
            data-demo="html-score"
            class="flex items-center gap-1.5 tabular-nums"
            :class="html.data.value.pass ? 'text-muted' : warningInk"
          >
            <Icon
              :name="html.data.value.pass ? 'lucide:check' : 'lucide:triangle-alert'"
              size="16"
              aria-hidden="true"
            />
            {{ t('checks.score', { score: html.data.value.score }) }}
          </span>
          <span class="text-muted max-sm:hidden">{{ t('checks.found', { count: html.data.value.features }, html.data.value.features) }}</span>
          <div
            v-if="html.data.value.issues.length"
            role="radiogroup"
            data-demo="html-check-view"
            :aria-label="t('checks.view')"
            :class="[segmentedTrack, 'ml-auto select-none']"
          >
            <button
              v-for="option in views"
              :key="option.id"
              type="button"
              role="radio"
              :aria-checked="view === option.id"
              :class="segmentedItem()"
              @click="view = option.id"
            >
              {{ t(option.label) }}
            </button>
          </div>
        </template>
      </div>

      <p
        v-if="!message.has_html"
        class="text-muted"
      >
        {{ t('checks.noHtml') }}
      </p>
      <div
        v-else-if="html.isPending.value"
        class="flex py-2 text-muted"
      >
        <Spinner />
      </div>
      <p
        v-else-if="html.isError.value"
        class="text-destructive"
      >
        {{ t('checks.loadFailed') }}
      </p>
      <template v-else-if="html.data.value">
        <p
          v-if="!html.data.value.issues.length"
          class="flex items-center gap-1.5 text-muted"
        >
          {{ t('checks.allSupported') }}
        </p>
        <ul v-else-if="view === 'feature'">
          <li
            v-for="issue in html.data.value.issues"
            :key="issueKey(issue)"
            data-demo="html-issue"
            :class="row"
          >
            <Icon
              :name="issue.severity === 'error' ? 'lucide:circle-x' : 'lucide:circle-alert'"
              size="16"
              class="mt-0.5 shrink-0"
              :class="issue.severity === 'error' && !html.data.value.pass ? warningInk : 'text-muted'"
              aria-hidden="true"
            />
            <div class="flex min-w-0 flex-1 flex-col gap-0.5">
              <div class="flex flex-wrap items-baseline gap-x-3">
                <a
                  :href="featureUrl(issue.feature)"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="font-medium text-primary underline-offset-4 hover:underline"
                  :aria-label="t('checks.openFeature', { feature: issue.title })"
                >{{ issue.title }}</a>
                <span
                  v-if="issue.line"
                  class="text-muted tabular-nums"
                >{{ t('checks.line', { line: issue.line }) }}</span>
              </div>
              <p class="text-muted">
                {{ t(issue.severity === 'error' ? 'checks.unsupported' : 'checks.partial', { clients: clientList(issue).shown.join(', ') }) }}
                <button
                  v-if="clientList(issue).more"
                  type="button"
                  class="cursor-pointer text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
                  @click="expand(issue)"
                >
                  {{ t('checks.more', { count: clientList(issue).more }) }}
                </button>
              </p>
            </div>
          </li>
        </ul>
        <ul v-else>
          <li
            v-for="client in failingClients"
            :key="client.client"
            data-demo="client-score"
            :class="row"
          >
            <span
              class="w-8 shrink-0 text-right tabular-nums"
              :class="client.unsupported.length && !html.data.value.pass ? warningInk : 'text-muted'"
            >{{ client.score }}</span>
            <div class="flex min-w-0 flex-1 flex-col gap-0.5">
              <span class="text-primary">{{ client.client }}</span>
              <span
                v-if="client.unsupported.length"
                class="text-muted"
              >{{ t('checks.clientUnsupported', { features: titled(client.unsupported) }) }}</span>
              <span
                v-if="client.partial.length"
                class="text-muted"
              >{{ t('checks.clientPartial', { features: titled(client.partial) }) }}</span>
            </div>
          </li>
          <li
            v-if="fineClients"
            :class="[row, 'text-muted']"
          >
            {{ t('checks.clientsFine', { count: fineClients }, fineClients) }}
          </li>
        </ul>
      </template>
    </section>

    <section
      data-demo="link-check"
      class="border-t border-hairline px-5 py-4 max-sm:px-4"
      :aria-label="t('checks.links')"
    >
      <div class="flex flex-wrap items-center gap-x-3 gap-y-2 pb-3">
        <h3 class="font-medium text-primary">{{ t('checks.links') }}</h3>
        <span
          v-if="checked"
          data-demo="link-summary"
          class="tabular-nums"
          :class="broken ? warningInk : 'text-muted'"
        >{{ t('checks.summary', { checked: checked.items.length - skipped, broken }) }}</span>
        <span
          v-if="checked?.checked_at"
          class="text-muted max-sm:hidden"
        >{{ t('checks.checkedAt', { when: formatWhen(checked.checked_at, now, dateLocale, words) }) }}</span>
        <Button
          v-if="message.links.length"
          variant="fill"
          size="sm"
          class="ml-auto"
          data-demo="run-link-check"
          :disabled="run.isPending.value"
          @click="run.mutate({ id: message.id })"
        >
          <Spinner v-if="run.isPending.value" />
          <Icon
            v-else
            name="lucide:refresh-cw"
          />
          {{ run.isPending.value ? t('checks.running') : checked ? t('checks.again') : t('checks.run') }}
        </Button>
      </div>
      <p
        v-if="!message.links.length"
        class="text-muted"
      >
        {{ t('checks.noLinks') }}
      </p>
      <p
        v-else-if="!checked"
        class="text-muted"
      >
        {{ t('checks.privacy') }}
      </p>
      <div
        v-if="skipped"
        data-demo="one-time-skipped"
        class="flex flex-wrap items-center gap-x-3 gap-y-1 pb-2 text-muted"
      >
        {{ t('checks.skippedNote', { count: skipped }, skipped) }}
        <Button
          variant="link"
          size="sm"
          data-demo="run-one-time"
          :disabled="run.isPending.value"
          @click="run.mutate({ id: message.id, includeOneTime: true })"
        >
          {{ t('checks.includeOneTime') }}
        </Button>
      </div>
      <p
        v-if="run.isError.value"
        class="pt-2 text-destructive"
      >
        {{ t('checks.runFailed') }}
      </p>
      <ul v-if="checked && message.links.length">
        <li
          v-for="item in checked.items"
          :key="item.url"
          data-demo="link-result"
          :data-ok="item.ok"
          :data-skipped="item.skipped"
          :class="[row, 'items-center @max-[32rem]:flex-col @max-[32rem]:items-stretch @max-[32rem]:gap-0.5']"
        >
          <span
            class="w-36 shrink-0 tabular-nums @max-[32rem]:w-auto"
            :class="item.ok || item.skipped ? 'text-muted' : warningInk"
          >{{ status(item) }}</span>
          <span class="flex min-w-0 flex-1 flex-col gap-0.5">
            <span
              class="truncate text-foreground select-text"
              :title="item.url"
            >{{ item.url }}</span>
            <span
              v-if="item.final_url"
              class="truncate text-muted select-text"
              :title="item.final_url"
            >{{ t('checks.redirectedTo', { url: item.final_url }) }}</span>
          </span>
          <span
            v-if="!item.skipped"
            class="shrink-0 text-muted tabular-nums @max-[32rem]:hidden"
          >{{ t('checks.ms', { ms: item.ms }) }}</span>
        </li>
      </ul>
    </section>
  </div>
</template>
