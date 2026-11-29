import { createSharedComposable } from '@vueuse/core'
import { ref, watchEffect } from 'vue'

export const densities = ['comfortable', 'compact'] as const

export type Density = (typeof densities)[number]

/** Shared with the inline script in index.html, which applies the attribute before first paint. */
const STORAGE_KEY = 'mailroom:density'

const isDensity = (value: unknown): value is Density => densities.some((density) => density === value)

const readStored = (): Density => {
  try {
    const stored = window.localStorage.getItem(STORAGE_KEY)
    return isDensity(stored) ? stored : 'comfortable'
  } catch {
    return 'comfortable'
  }
}

const useDensityBase = () => {
  const density = ref<Density>(readStored())

  watchEffect(() => {
    document.documentElement.dataset.density = density.value
  })

  const setDensity = (next: Density): void => {
    density.value = next
    try {
      window.localStorage.setItem(STORAGE_KEY, next)
    } catch {
      // The density still applies for this session.
    }
  }

  return { density, setDensity, densities }
}

/** Row heights and shell padding, kept in browser storage. */
export const useDensity = createSharedComposable(useDensityBase)
