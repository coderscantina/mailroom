/**
 * What a message's reader header shows under From and To. Each part is null until its
 * milestone fills it from the message detail: the code and link with 05, the check with 09.
 */
export interface ReaderFacts {
  /** The primary code, null without one. */
  code: string | null
  /** The primary link, null without one. */
  link: { url: string; kind: string } | null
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
