/** The most tags a message can have (mail model, "Tags"). */
export const MAX_TAGS = 32

/**
 * A tag name as the server stores it: trimmed and lowercased, every character outside
 * `[a-z0-9._-]` replaced by `-`, leading `-`, `.` and `_` removed, cut at 64. `null` when
 * nothing is left. The server normalizes again; this only shows the stored form early.
 */
export function normalizeTag(raw: string): string | null {
  const mapped = [...raw.trim().toLowerCase()].map((char) => (/[a-z0-9._-]/.test(char) ? char : '-')).join('')
  const name = [...mapped.replace(/^[-._]+/, '')].slice(0, 64).join('')
  return name || null
}

/** Names typed into one field, split at commas, normalized and without duplicates. */
export function parseTags(text: string): string[] {
  return [...new Set(text.split(',').flatMap((part) => normalizeTag(part) ?? []))]
}

/**
 * What a tag edit sends: tags the messages did not have yet, and tags the user took off.
 * `before` is every tag any of the edited messages has.
 */
export function tagChange(before: readonly string[], after: readonly string[]): { add: string[]; remove: string[] } {
  return {
    add: after.filter((tag) => !before.includes(tag)),
    remove: before.filter((tag) => !after.includes(tag)),
  }
}
