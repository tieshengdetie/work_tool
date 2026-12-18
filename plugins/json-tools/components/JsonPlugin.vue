<script setup lang="ts">
import { onUnmounted, ref } from 'vue'
import JsonWorkbench from '../../sdk/components/JsonWorkbench.vue'
import { subscribe, workspace } from '../../sdk'

defineProps<{ input: string | null }>()
const editor = ref<InstanceType<typeof JsonWorkbench>>()
onUnmounted(subscribe('workspace.find', () => { void editor.value?.openSearch() }))
</script>

<template>
  <main class="plugin-page json-plugin-page" aria-label="JSON 工具">
    <JsonWorkbench ref="editor" :initial-text="input ?? ''" @edit="workspace.dirty(true)" />
  </main>
</template>

<style scoped>
.json-plugin-page { display: flex; flex-direction: column; height: 100vh; max-width: none; padding: 12px; min-height: 0; }
@media (max-width: 560px) { .json-plugin-page { padding: 6px; } }
</style>
