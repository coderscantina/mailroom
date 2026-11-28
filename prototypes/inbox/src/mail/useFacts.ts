import { brokenLinks, checkFailed, primaryCode, primaryLink, type Message } from '~/mail/types'
import { useCopy } from '~/mail/useCopy'

/** The test facts of a message, as the reader header shows them: primary code and link, checks. */
export const useFacts = (message: () => Message) => {
  const { copied, copy } = useCopy()
  const code = computed(() => primaryCode(message()))
  const link = computed(() => primaryLink(message()))
  const failed = computed(() => checkFailed(message()))
  const broken = computed(() => brokenLinks(message()).length)
  const linkLabel = computed(() => {
    if (!link.value) return ''
    const url = new URL(link.value.url)
    return `${url.host}${url.pathname}`
  })
  const linkKind = computed(() => (link.value ? `${link.value.kind} link` : ''))
  return { copied, copy, code, link, failed, broken, linkLabel, linkKind }
}
