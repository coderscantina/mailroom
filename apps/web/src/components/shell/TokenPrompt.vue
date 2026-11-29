<script setup lang="ts">
// The token prompt from decision 0005. The server answers with an HttpOnly session cookie.
import { ApiError } from '~/api/client'
import Icon from '~/components/Icon.vue'
import { Button } from '~/components/ui/button'
import { Input } from '~/components/ui/input'
import { useSignIn } from '~/composables/useAccess'
import { useI18n } from '~/plugins/i18n'

const { t } = useI18n()
const signIn = useSignIn()
const token = ref('')

const error = computed(() => {
  const failure = signIn.error.value
  if (!failure) return null
  return failure instanceof ApiError && failure.code === 'unauthorized' ? t('auth.wrongToken') : t('auth.failed')
})

const submit = () => {
  if (token.value.trim()) signIn.mutate(token.value.trim())
}
</script>

<template>
  <main
    data-demo="token-prompt"
    class="grid min-h-svh place-items-center bg-sidebar px-4 text-sm"
  >
    <form
      class="flex w-full max-w-sm flex-col gap-5 rounded-panel bg-surface p-6 shadow-soft-lg"
      @submit.prevent="submit"
    >
      <div class="flex items-center gap-2 font-semibold text-primary select-none">
        <span class="grid size-6 place-items-center rounded-md bg-primary text-primary-foreground">
          <Icon
            name="lucide:inbox"
            size="15"
            aria-hidden="true"
          />
        </span>
        Mailroom
      </div>
      <div class="flex flex-col gap-1">
        <h1 class="text-lg font-semibold text-primary">{{ t('auth.title') }}</h1>
        <p class="text-muted">{{ t('auth.description') }}</p>
      </div>
      <div class="flex flex-col gap-1.5">
        <label
          for="token"
          class="font-medium text-primary"
        >{{ t('auth.token') }}</label>
        <Input
          id="token"
          v-model="token"
          type="password"
          autocomplete="current-password"
          :aria-invalid="error ? 'true' : undefined"
          :aria-describedby="error ? 'token-error' : undefined"
          autofocus
        />
        <p
          v-if="error"
          id="token-error"
          class="text-destructive"
          role="alert"
        >
          {{ error }}
        </p>
      </div>
      <Button
        type="submit"
        variant="primary"
        :loading="signIn.isPending.value"
      >
        {{ t('auth.signIn') }}
      </Button>
    </form>
  </main>
</template>
