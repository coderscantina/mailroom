import type { Code, Link } from '~/generated'

import type { ReaderFacts } from './facts'

/** The primary code and link of a message, in the shape the reader header's copy controls take. */
export function primaryFacts(links: readonly Link[], codes: readonly Code[]): Pick<ReaderFacts, 'code' | 'link'> {
  const link = links.find((candidate) => candidate.primary)
  return {
    code: codes.find((candidate) => candidate.primary)?.value ?? null,
    link: link ? { url: link.url, kind: link.kind } : null,
  }
}
