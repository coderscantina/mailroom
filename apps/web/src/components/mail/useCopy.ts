import { onScopeDispose, ref } from 'vue'

/** Copies text and remembers which key was copied for a moment, so a button can show a check. */
export function useCopy() {
  const copied = ref<string | null>(null)
  let timer: ReturnType<typeof setTimeout> | undefined

  const copy = async (key: string, text: string) => {
    await navigator.clipboard?.writeText(text).catch(() => undefined)
    copied.value = key
    clearTimeout(timer)
    timer = setTimeout(() => (copied.value = null), 1400)
  }

  onScopeDispose(() => clearTimeout(timer))
  return { copied, copy }
}
