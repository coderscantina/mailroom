<script setup lang="ts">
// The tag editor `t` opens for the open message or the picked ones: the tags as chips with a
// field to type more, known tags to pick from, and one save that sends only what changed.
import { ApiError } from '~/api/client'
import Icon from '~/components/Icon.vue'
import { MAX_TAGS, normalizeTag, parseTags } from '~/components/mail/tags'
import { Button } from '~/components/ui/button'
import { Dialog, DialogContent, DialogFooter, DialogHeaderCombined } from '~/components/ui/dialog'
import { type TagEditing, useTagEditor, useTags } from '~/composables/useTags'
import { useI18n } from '~/plugins/i18n'

const { t } = useI18n()
const editor = useTagEditor()
const known = useTags(null)

const tags = ref<string[]>([])
const draft = ref('')
const error = ref<string | null>(null)
const saving = ref(false)
/** The last request, so the dialog keeps its text while it fades out. */
const shown = ref<TagEditing | null>(null)
const field = ref<HTMLInputElement | null>(null)

watch(editor.editing, (next) => {
  if (!next) return
  shown.value = next
  tags.value = [...next.tags]
  draft.value = ''
  error.value = null
})

const open = computed({
  get: () => editor.editing.value !== null,
  set: (next) => {
    if (!next) editor.editing.value = null
  },
})

const many = computed(() => (shown.value?.ids.length ?? 0) > 1)
const tooMany = computed(() => tags.value.length > MAX_TAGS)
const suggestions = computed(() => {
  const typed = normalizeTag(draft.value) ?? ''
  return (known.data.value?.items ?? [])
    .map((item) => item.name)
    .filter((name) => !tags.value.includes(name) && name.startsWith(typed))
    .slice(0, 8)
})

const add = (names: string[]) => {
  tags.value = [...tags.value, ...names.filter((name) => !tags.value.includes(name))]
}
const addDraft = () => {
  add(parseTags(draft.value))
  draft.value = ''
}
const remove = (name: string) => {
  tags.value = tags.value.filter((tag) => tag !== name)
  field.value?.focus()
}
const pick = (name: string) => {
  add([name])
  draft.value = ''
  field.value?.focus()
}

const save = async () => {
  addDraft()
  if (tooMany.value || saving.value) return
  saving.value = true
  error.value = null
  try {
    await editor.save(tags.value)
  } catch (failure) {
    error.value = failure instanceof ApiError ? t('tags.failed', { message: failure.message }) : String(failure)
  } finally {
    saving.value = false
  }
}

const keydown = (event: KeyboardEvent) => {
  if (event.key === ',' || (event.key === 'Enter' && draft.value.trim())) {
    event.preventDefault()
    addDraft()
  } else if (event.key === 'Enter') {
    event.preventDefault()
    void save()
  } else if (event.key === 'Backspace' && !draft.value && tags.value.length > 0) {
    tags.value = tags.value.slice(0, -1)
  }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="sm:max-w-md"
      submit-shortcut
      @open-auto-focus.prevent="field?.focus()"
      @submit="save"
    >
      <div
        data-demo="tag-editor"
        class="grid gap-4"
      >
        <DialogHeaderCombined
          :title="many ? t('tags.titleMany', { count: shown?.ids.length ?? 0 }) : t('tags.titleOne')"
          :description="many ? t('tags.hintMany') : t('tags.hintOne')"
        />
        <div
          class="flex min-h-9 flex-wrap items-center gap-1.5 rounded-md border border-input-border bg-input px-2 py-1.5 focus-within:border-ring"
          :class="tooMany && 'border-destructive'"
          @click="field?.focus()"
        >
          <span
            v-for="tag in tags"
            :key="tag"
            data-demo="tag-chip"
            class="flex h-6 items-center gap-0.5 rounded-md bg-fill pr-0.5 pl-1.5 text-primary select-text"
          >
            {{ tag }}
            <button
              type="button"
              class="grid size-5 cursor-pointer place-items-center rounded-sm text-muted transition-colors duration-150 hover:bg-fill-strong hover:text-primary focus-visible:outline-2 focus-visible:outline-ring"
              :aria-label="t('tags.remove', { tag })"
              @click.stop="remove(tag)"
            >
              <Icon
                name="lucide:x"
                size="13"
              />
            </button>
          </span>
          <input
            ref="field"
            v-model="draft"
            data-demo="tag-input"
            :aria-label="t('tags.add')"
            :placeholder="tags.length === 0 ? t('tags.add') : ''"
            :aria-invalid="tooMany ? 'true' : undefined"
            :aria-describedby="tooMany || error ? 'tag-error' : undefined"
            class="h-6 min-w-24 flex-1 bg-transparent px-1 text-primary outline-none placeholder:text-muted"
            @keydown="keydown"
          >
        </div>
        <div
          v-if="suggestions.length > 0"
          class="flex flex-col gap-1.5"
        >
          <span class="text-muted">{{ t('tags.known') }}</span>
          <div class="flex flex-wrap gap-1.5">
            <button
              v-for="name in suggestions"
              :key="name"
              type="button"
              class="flex h-7 cursor-pointer items-center gap-1 rounded-md bg-fill px-2 text-foreground transition-colors duration-150 hover:bg-fill-strong focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
              @click="pick(name)"
            >
              <Icon
                name="lucide:plus"
                size="13"
                class="text-muted"
                aria-hidden="true"
              />
              {{ name }}
            </button>
          </div>
        </div>
        <p
          v-if="tooMany || error"
          id="tag-error"
          class="text-destructive"
          role="alert"
        >
          {{ tooMany ? t('tags.tooMany') : error }}
        </p>
        <DialogFooter class="gap-2 pt-2">
          <Button
            variant="fill"
            @click="open = false"
          >
            {{ t('actions.cancel') }}
          </Button>
          <Button
            variant="primary"
            data-demo="tag-save"
            :loading="saving"
            :disabled="tooMany"
            @click="save"
          >
            {{ t('tags.save') }}
          </Button>
        </DialogFooter>
      </div>
    </DialogContent>
  </Dialog>
</template>
