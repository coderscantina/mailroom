import type { HtmlCheck, LinkCheckList, LinkKind } from '~/generated'

/** What a message's reader header shows under From and To. */
export interface ReaderFacts {
  /** The primary code, null without one. */
  code: string | null
  /** The primary link, null without one. */
  link: { url: string; kind: LinkKind } | null
  /** The checks, null before they ran. No broken link and a passing score shows "Checks pass". */
  check: CheckFacts | null
}

export interface CheckFacts {
  /** A link is broken. Only this takes warning ink: the HTML score is a hint. */
  failed: boolean
  /** The HTML score, null without an HTML body. */
  score: number | null
  /** The HTML score is under the pass line. Shown as quiet text. */
  low: boolean
  /** Links the last link check found broken. */
  broken: number
}

/**
 * The header's check status from the HTML check and the last link check. Null when neither
 * has a result: a message without HTML whose links were never checked.
 */
export function checkFacts(html: HtmlCheck | undefined, links: LinkCheckList | undefined): CheckFacts | null {
  const ran = links?.checked_at ? links.items : null
  if (!html && !ran) return null
  const broken = ran?.filter((item) => !item.ok && !item.skipped).length ?? 0
  return { failed: broken > 0, score: html?.score ?? null, low: html ? !html.pass : false, broken }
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
