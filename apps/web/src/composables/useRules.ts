import { useQuery } from '@tanstack/vue-query'
import { computed, ref, toValue, type MaybeRefOrGetter } from 'vue'

import { api } from '~/api/client'
import { queryKeys } from '~/api/query-keys'
import type { Rule } from '~/generated'
import { queryClient } from '~/plugins/vue-query'

/** The tag rules of an inbox, in the order they run. */
export function useRules(inbox: MaybeRefOrGetter<string>) {
  return useQuery({
    queryKey: computed(() => queryKeys.rules(toValue(inbox))),
    queryFn: ({ signal }) => api.rules(toValue(inbox), signal),
  })
}

/** Replaces an inbox's rules. Returns them as stored, with the tags normalized. */
export async function saveRules(inbox: string, items: Rule[]): Promise<Rule[]> {
  const saved = await api.putRules(inbox, { items })
  queryClient.setQueryData(queryKeys.rules(inbox), saved)
  return saved.items
}

const rulesFor = ref<string | null>(null)

/** The one rules dialog, mounted in the inbox view and opened from the inbox menu. */
export function useRulesDialog() {
  return {
    inbox: rulesFor,
    open: (inbox: string): void => {
      rulesFor.value = inbox
    },
  }
}
