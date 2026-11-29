<script setup lang="ts">
// After Holocron apps/web/src/components/account/SettingsSection.vue (b606ff3): one topic of
// a settings page, the heading and its explanation on the left, the controls on the right.
// It stacks below about 40rem of container width. The parent draws the rules between
// sections.
defineProps<{
  id: string
  title: string
  description: string
}>()
</script>

<template>
  <section
    :aria-labelledby="`${id}-title`"
    class="@container py-8"
  >
    <div class="grid gap-5 @2xl:grid-cols-[minmax(0,15rem)_minmax(0,1fr)] @2xl:gap-10">
      <header class="grid content-start gap-1 select-none">
        <h2
          :id="`${id}-title`"
          class="text-base font-semibold text-primary"
        >
          {{ title }}
        </h2>
        <p class="text-pretty text-muted">{{ description }}</p>
      </header>
      <div class="grid min-w-0 content-start gap-3">
        <slot />
      </div>
    </div>
  </section>
</template>
