/** One line of a raw message, as the Source tab colors it. */
export type SourceLine =
  | { kind: 'header'; name: string; value: string }
  | { kind: 'continuation'; text: string }
  | { kind: 'boundary'; text: string }
  | { kind: 'body'; text: string }

/**
 * Splits a raw message into lines and tells headers from bodies: the message's own header
 * block, and the header block after each MIME boundary. A boundary is a line that starts
 * with `--` and names a `boundary=` parameter seen earlier.
 */
export function sourceLines(raw: string): SourceLine[] {
  const boundaries = new Set<string>()
  const lines: SourceLine[] = []
  let inHeaders = true
  for (const line of raw.split(/\r?\n/)) {
    if (inHeaders) {
      if (line === '') {
        inHeaders = false
        lines.push({ kind: 'body', text: '' })
        continue
      }
      for (const match of line.matchAll(/boundary="?([^";\s]+)"?/gi)) if (match[1]) boundaries.add(match[1])
      if (/^[ \t]/.test(line)) {
        lines.push({ kind: 'continuation', text: line })
        continue
      }
      const colon = line.indexOf(':')
      if (colon > 0) {
        lines.push({ kind: 'header', name: line.slice(0, colon + 1), value: line.slice(colon + 1) })
        continue
      }
    }
    const delimiter = line.startsWith('--') ? line.slice(2).replace(/--\s*$/, '').trimEnd() : null
    if (delimiter !== null && boundaries.has(delimiter)) {
      lines.push({ kind: 'boundary', text: line })
      // A closing delimiter ends the multipart; an opening one starts a part's headers.
      inHeaders = !line.trimEnd().endsWith(`${delimiter}--`)
      continue
    }
    lines.push({ kind: 'body', text: line })
  }
  return lines
}
