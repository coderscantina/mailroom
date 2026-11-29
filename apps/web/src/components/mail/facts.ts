/** What a message's reader header shows under From and To. Milestone 04 fills it from the message detail. */
export interface ReaderFacts {
  /** The primary code, null without one. */
  code: string | null
  /** The primary link, null without one. */
  link: { url: string; kind: string } | null
  /** The checks. `failed` false shows "Checks pass". */
  check: { failed: boolean; score: number; broken: number }
}

/** `shop.test/reset/abc` from a URL, for the link control's label. */
export function linkLabel(url: string): string {
  try {
    const parsed = new URL(url)
    return `${parsed.host}${parsed.pathname}`
  } catch {
    return url
  }
}
