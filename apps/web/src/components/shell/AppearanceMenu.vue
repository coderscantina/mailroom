<script setup lang="ts">
// After Holocron's AppUserMenu (b606ff3): the appearance and language choices, kept in this
// browser because Mailroom has no accounts.
import Icon from '~/components/Icon.vue'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from '~/components/ui/dropdown-menu'
import { accentColors, useAccentColor } from '~/composables/useAccentColor'
import { colorModes, type ColorMode, useColorMode } from '~/composables/useColorMode'
import { densities, type Density, useDensity } from '~/composables/useDensity'
import { useShortcutHelp } from '~/composables/useShortcuts'
import { isSupportedLocale, type MessageKey, useI18n } from '~/plugins/i18n'

const { t, locale, locales, setLocale } = useI18n()
const { mode, isDark, setMode } = useColorMode()
const { accent, setAccent } = useAccentColor()
const { density, setDensity } = useDensity()
const shortcutHelp = useShortcutHelp()

const modeIcons: Record<ColorMode, string> = { light: 'lucide:sun', dark: 'lucide:moon', system: 'lucide:monitor' }
const modeLabels: Record<ColorMode, MessageKey> = {
  light: 'appearance.light',
  dark: 'appearance.dark',
  system: 'appearance.system',
}
const densityLabels: Record<Density, MessageKey> = {
  comfortable: 'appearance.comfortable',
  compact: 'appearance.compact',
}

const onMode = (value: unknown) => {
  const next = colorModes.find((entry) => entry === value)
  if (next) setMode(next)
}
const onAccent = (value: unknown) => {
  const next = accentColors.find((entry) => entry === value)
  if (next) setAccent(next)
}
const onDensity = (value: unknown) => {
  const next = densities.find((entry) => entry === value)
  if (next) setDensity(next)
}
const onLocale = (value: unknown) => {
  if (typeof value === 'string' && isSupportedLocale(value)) setLocale(value)
}
</script>

<template>
  <DropdownMenu>
    <DropdownMenuTrigger
      data-demo="appearance"
      class="grid size-8 shrink-0 cursor-pointer place-items-center rounded-md text-sidebar-muted transition-colors duration-150 ease-butter hover:bg-fill hover:text-primary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring data-[state=open]:bg-fill"
      :aria-label="t('appearance.label')"
    >
      <Icon
        name="lucide:settings-2"
        size="16"
      />
    </DropdownMenuTrigger>
    <DropdownMenuContent
      align="end"
      side="top"
      class="w-56"
    >
      <DropdownMenuLabel>{{ t('appearance.label') }}</DropdownMenuLabel>
      <DropdownMenuSub>
        <DropdownMenuSubTrigger>
          <Icon :name="isDark ? modeIcons.dark : modeIcons.light" />
          {{ t('appearance.theme') }}
        </DropdownMenuSubTrigger>
        <DropdownMenuSubContent>
          <DropdownMenuRadioGroup
            :model-value="mode"
            @update:model-value="onMode"
          >
            <DropdownMenuRadioItem
              v-for="option in colorModes"
              :key="option"
              :value="option"
            >
              <Icon :name="modeIcons[option]" />
              {{ t(modeLabels[option]) }}
            </DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
        </DropdownMenuSubContent>
      </DropdownMenuSub>
      <DropdownMenuSub>
        <DropdownMenuSubTrigger>
          <span
            class="size-4 rounded-full bg-accent"
            aria-hidden="true"
          />
          {{ t('appearance.accent') }}
        </DropdownMenuSubTrigger>
        <DropdownMenuSubContent>
          <DropdownMenuRadioGroup
            :model-value="accent"
            @update:model-value="onAccent"
          >
            <DropdownMenuRadioItem
              v-for="option in accentColors"
              :key="option"
              :value="option"
            >
              <span
                :data-accent="option"
                class="size-3.5 rounded-full bg-accent"
                aria-hidden="true"
              />
              {{ t(`appearance.accents.${option}`) }}
            </DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
        </DropdownMenuSubContent>
      </DropdownMenuSub>
      <DropdownMenuSub>
        <DropdownMenuSubTrigger>
          <Icon name="lucide:rows-3" />
          {{ t('appearance.density') }}
        </DropdownMenuSubTrigger>
        <DropdownMenuSubContent>
          <DropdownMenuRadioGroup
            :model-value="density"
            @update:model-value="onDensity"
          >
            <DropdownMenuRadioItem
              v-for="option in densities"
              :key="option"
              :value="option"
            >
              {{ t(densityLabels[option]) }}
            </DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
        </DropdownMenuSubContent>
      </DropdownMenuSub>
      <DropdownMenuSub>
        <DropdownMenuSubTrigger>
          <Icon name="lucide:languages" />
          {{ t('appearance.language') }}
        </DropdownMenuSubTrigger>
        <DropdownMenuSubContent>
          <DropdownMenuRadioGroup
            :model-value="locale"
            @update:model-value="onLocale"
          >
            <DropdownMenuRadioItem
              v-for="entry in locales"
              :key="entry.code"
              :value="entry.code"
              :lang="entry.code"
            >
              {{ entry.name }}
            </DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
        </DropdownMenuSubContent>
      </DropdownMenuSub>
      <DropdownMenuSeparator />
      <DropdownMenuItem @select="shortcutHelp.show()">
        <Icon name="lucide:keyboard" />
        {{ t('shortcuts.title') }}
        <DropdownMenuShortcut>?</DropdownMenuShortcut>
      </DropdownMenuItem>
    </DropdownMenuContent>
  </DropdownMenu>
</template>
