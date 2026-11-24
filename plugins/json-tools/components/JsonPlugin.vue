<script setup lang="ts">
import JsonWorkbench from '../../sdk/components/JsonWorkbench.vue'
import { workspace } from '../../sdk'
defineProps<{ input: string | null }>()
</script>

<template>
  <main class="plugin-page json-plugin-page" aria-label="JSON 工具">
    <JsonWorkbench :initial-text="input ?? ''" @edit="workspace.dirty(true)" />
  </main>
</template>

<style scoped>
.json-plugin-page { display: flex; flex-direction: column; height: 100vh; padding: 12px; min-height: 0; }
</style>
