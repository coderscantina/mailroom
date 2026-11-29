<script setup lang="ts">
// The tag rules of one inbox: a query and the tags it adds, in the order they run, saved as a
// whole. Self-contained, so it can sit in a dialog now and in the inbox settings view later.
import { ApiError } from '~/api/client'
import Icon from '~/components/Icon.vue'
import { parseTags } from '~/components/mail/tags'
import { Button } from '~/components/ui/button'
import { Input } from '~/components/ui/input'
import { Spinner } from '~/components/ui/spinner'
import { saveRules, useRules } from '~/composables/useRules'
import { useI18n } from '~/plugins/i18n'

/** Rules one inbox may have (api.md, Limits). */
const MAX_RULES = 50

const props = defineProps<{ inbox: string }>()

const { t } = useI18n()
const rules = useRules(() => props.inbox)

interface Row {
  key: number
  q: string
  tags: string
}

let nextKey = 0
const rows = ref<Row[]>([])
const saved = ref('')
const saving = ref(false)
const justSaved = ref(false)
/** The rule the server or the check refused, with why. */
const problem = ref<{ index: number | null; message: string } | null>(null)

const serialize = (list: Row[]) => JSON.stringify(list.map((row) => ({ q: row.q.trim(), tags: parseTags(row.tags) })))
const dirty = computed(() => serialize(rows.value) !== saved.value)

const load = (items: { q: string; tags: string[] }[]) => {
  rows.value = items.map((rule) => ({ key: nextKey++, q: rule.q, tags: rule.tags.join(', ') }))
  saved.value = serialize(rows.value)
  problem.value = null
}

watch(
  () => rules.data.value,
  (data) => {
    if (data) load(data.items)
  },
  { immediate: true }
)

const add = () => {
  rows.value = [...rows.value, { key: nextKey++, q: '', tags: '' }]
  justSaved.value = false
  void nextTick(() => document.getElementById(`rule-q-${rows.value.length - 1}`)?.focus())
}

const remove = (index: number) => {
  rows.value = rows.value.filter((_, at) => at !== index)
}

const move = (index: number, offset: -1 | 1) => {
  const next = [...rows.value]
  const [row] = next.splice(index, 1)
  if (!row) return
  next.splice(index + offset, 0, row)
  rows.value = next
}

const save = async () => {
  const items = rows.value.map((row) => ({ q: row.q.trim(), tags: parseTags(row.tags) }))
  const untagged = items.findIndex((rule) => rule.tags.length === 0)
  if (untagged >= 0) {
    problem.value = { index: untagged, message: t('rules.needsTag') }
    return
  }
  saving.value = true
  problem.value = null
  try {
    load(await saveRules(props.inbox, items))
    justSaved.value = true
  } catch (failure) {
    if (failure instanceof ApiError) {
      const rule = failure.body.error.details?.rule
      problem.value = typeof rule === 'number'
        ? { index: rule, message: failure.message }
        : { index: null, message: t('rules.failed', { message: failure.message }) }
    } else {
      problem.value = { index: null, message: String(failure) }
    }
  } finally {
    saving.value = false
  }
}

defineExpose({ dirty })
</script>

<template>
  <div
    data-demo="rules-editor"
    class="flex min-h-0 flex-col gap-4"
  >
    <div
      v-if="rules.isPending.value"
      class="flex justify-center py-6 text-muted"
    >
      <Spinner />
    </div>
    <p
      v-else-if="rules.isError.value"
      class="text-destructive"
      role="alert"
    >
      {{ t('rules.loadFailed') }}
    </p>
    <template v-else>
      <p
        v-if="rows.length === 0"
        class="rounded-control bg-fill px-3 py-3 text-muted"
      >
        {{ t('rules.empty') }}
      </p>
      <ol
        v-else
        class="flex flex-col divide-y divide-hairline"
      >
        <li
          v-for="(row, index) in rows"
          :key="row.key"
          data-demo="rule"
          class="grid gap-2 py-3 first:pt-0"
        >
          <div class="flex items-center gap-1">
            <span class="mr-auto font-medium text-primary">{{ t('rules.rule', { index: index + 1 }) }}</span>
            <Button
              variant="ghost"
              size="icon"
              class="text-muted hover:text-primary"
              :disabled="index === 0"
              :aria-label="t('rules.up', { index: index + 1 })"
              @click="move(index, -1)"
            >
              <Icon name="lucide:arrow-up" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              class="text-muted hover:text-primary"
              :disabled="index === rows.length - 1"
              :aria-label="t('rules.down', { index: index + 1 })"
              @click="move(index, 1)"
            >
              <Icon name="lucide:arrow-down" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              class="text-muted hover:text-primary"
              :aria-label="t('rules.remove', { index: index + 1 })"
              @click="remove(index)"
            >
              <Icon name="lucide:trash-2" />
            </Button>
          </div>
          <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,12rem)]">
            <label class="grid min-w-0 gap-1">
              <span class="text-muted">{{ t('rules.query') }}</span>
              <Input
                :id="`rule-q-${index}`"
                v-model="row.q"
                data-demo="rule-query"
                class="font-mono"
                spellcheck="false"
                autocomplete="off"
                :placeholder="t('rules.queryPlaceholder')"
                :aria-invalid="problem?.index === index ? 'true' : undefined"
                :aria-describedby="problem?.index === index ? `rule-error-${index}` : undefined"
              />
            </label>
            <label class="grid min-w-0 gap-1">
              <span class="text-muted">{{ t('rules.tags') }}</span>
              <Input
                v-model="row.tags"
                data-demo="rule-tags"
                spellcheck="false"
                autocomplete="off"
                :placeholder="t('rules.tagsPlaceholder')"
              />
            </label>
          </div>
          <p
            v-if="problem?.index === index"
            :id="`rule-error-${index}`"
            class="text-warning-background dark:text-warning-foreground"
            role="alert"
          >
            {{ problem.message }}
          </p>
        </li>
      </ol>
      <p
        v-if="problem && problem.index === null"
        class="text-destructive"
        role="alert"
      >
        {{ problem.message }}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          variant="fill"
          data-demo="rule-add"
          :disabled="rows.length >= MAX_RULES"
          @click="add"
        >
          <Icon name="lucide:plus" />
          {{ t('rules.add') }}
        </Button>
        <span
          class="ml-auto text-muted"
          aria-live="polite"
        >{{ justSaved && !dirty ? t('rules.saved') : '' }}</span>
        <Button
          variant="primary"
          data-demo="rules-save"
          :loading="saving"
          :disabled="!dirty"
          @click="save"
        >
          {{ t('rules.save') }}
        </Button>
      </div>
    </template>
  </div>
</template>
