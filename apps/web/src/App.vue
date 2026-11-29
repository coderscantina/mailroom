<script setup lang="ts">
import CommandPalette from '~/components/CommandPalette.vue'
import KeyboardShortcutsDialog from '~/components/KeyboardShortcutsDialog.vue'
import AppFrame from '~/components/shell/AppFrame.vue'
import TokenPrompt from '~/components/shell/TokenPrompt.vue'
import { needsToken } from '~/composables/useAccess'
</script>

<template>
  <TokenPrompt v-if="needsToken" />
  <template v-else>
    <AppFrame>
      <RouterView />
    </AppFrame>
    <CommandPalette />
    <KeyboardShortcutsDialog />
  </template>
</template>
