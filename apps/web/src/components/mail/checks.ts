import type { LinkCheck } from '~/generated'

/** The caniemail page of a feature. Opening it is the reader's own click. */
export const featureUrl = (feature: string): string => `https://www.caniemail.com/features/${encodeURIComponent(feature)}/`

/** The first `max` names, and how many are left over. */
export function firstNames(names: readonly string[], max: number): { shown: string[]; more: number } {
  const shown = names.length > max + 1 ? names.slice(0, max) : [...names]
  return { shown, more: names.length - shown.length }
}

/** `200`, or `301 → 302 → 200` after redirects. Null when no answer came. */
export function statusChain(result: LinkCheck): string | null {
  if (result.status === null) return null
  return [...result.redirects.map((redirect) => redirect.status), ...(result.error ? [] : [result.status])].join(' → ')
}
