import { api } from '~/api/client'
import { queryKeys } from '~/api/query-keys'
import type { Release, ReleaseRequest } from '~/generated'
import { queryClient } from '~/plugins/vue-query'

/** Sends a message to the relay. The reader reads the message again to show the record. */
export async function releaseMessage(id: string, request: ReleaseRequest): Promise<Release> {
  try {
    return await api.release(id, request)
  } finally {
    void queryClient.invalidateQueries({ queryKey: queryKeys.message(id), exact: true })
  }
}
