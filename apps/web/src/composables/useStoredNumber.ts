import { ref, watch, type Ref } from 'vue'

const read = (key: string): string | null => {
  try {
    return window.localStorage.getItem(key)
  } catch {
    // Private-mode Safari throws on access rather than returning null.
    return null
  }
}

/** A number kept in browser storage under `key`, clamped to `min` and `max`. */
export function useStoredNumber(key: string, fallback: number, min: number, max: number) {
  const clamp = (value: number) => Math.min(max, Math.max(min, Math.round(value)))
  const stored = Number(read(key))
  const value: Ref<number> = ref(Number.isFinite(stored) && stored > 0 ? clamp(stored) : fallback)
  watch(value, (next) => {
    try {
      window.localStorage.setItem(key, String(next))
    } catch {
      // Storage is unavailable; the value still applies for this session.
    }
  })
  return {
    value,
    min,
    max,
    set: (next: number) => {
      value.value = clamp(next)
    },
    reset: () => {
      value.value = fallback
    },
  }
}
