import { useMutation } from '@tanstack/vue-query'
import { ref } from 'vue'

import { api } from '~/api/client'
import { live } from '~/api/live'
import { queryClient } from '~/plugins/vue-query'

/**
 * Set when a request answered 401: the server has an access token (decision 0005) and this
 * browser lacks it. App.vue shows the token prompt while it is set.
 */
export const needsToken = ref(false)

/** Raises `needsToken` on any 401. Call once, before the first request. */
export function watchUnauthorized(): void {
  api.onUnauthorized(() => {
    needsToken.value = true
  })
}

/** The prompt's sign-in: the server sets the session cookie, then everything re-reads. */
export function useSignIn() {
  return useMutation({
    mutationFn: (token: string) => api.signIn({ token }),
    onSuccess: async () => {
      needsToken.value = false
      await queryClient.invalidateQueries()
      live.restart()
    },
  })
}

/** Clears the session cookie and shows the prompt again. */
export async function signOut(): Promise<void> {
  await api.signOut()
  queryClient.clear()
  needsToken.value = true
}
