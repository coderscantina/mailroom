/**
 * Whether `address` passes the relay's allowlist: it matches a pattern where `*` stands for
 * any run of characters, ignoring case. An empty allowlist passes everyone. Mirrors
 * `mailroom_mail::release::allowed`, so the dialog shows the server's answer before sending.
 */
export function allowed(patterns: readonly string[], address: string): boolean {
  if (patterns.length === 0) return true
  const text = address.trim().toLowerCase()
  return patterns.some((pattern) => {
    const parts = pattern.trim().toLowerCase().split('*').map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
    return new RegExp(`^${parts.join('.*')}$`, 's').test(text)
  })
}

/** Recipients typed into one field, split at commas, semicolons, spaces and line breaks. */
export function parseRecipients(text: string): string[] {
  return [...new Set(text.split(/[\s,;]+/).filter(Boolean))]
}
