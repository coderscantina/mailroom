import type { LinkKind } from '~/generated'

/**
 * What a message's reader header shows under From and To, from the message detail. The
 * check stays null until milestone 09 fills it.
 */
export interface ReaderFacts {
  /** The primary code, null without one. */
  code: string | null
  /** The primary link, null without one. */
  link: { url: string; kind: LinkKind } | null
  /** The checks, null before they ran. `failed` false shows "Checks pass". */
  check: { failed: boolean; score: number; broken: number } | null
}

/** Whether the facts row has anything to show. */
export const hasFacts = (facts: ReaderFacts): boolean => Boolean(facts.code || facts.link || facts.check)

/** `shop.test/reset/abc` from a URL, for the link control's label. */
export function linkLabel(url: string): string {
  try {
    const parsed = new URL(url)
    return `${parsed.host}${parsed.pathname}`
  } catch {
    return url
  }
}
