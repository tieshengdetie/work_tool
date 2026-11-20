<script setup lang="ts">
import { onBeforeUnmount, onMounted, onUnmounted, ref } from 'vue'
import { ArrowLeft, ExternalLink } from '@lucide/vue'
import { desktop, unwrap } from '../api'
import { isClipboardJson } from '../json-document'
import JsonWorkbench from './JsonWorkbench.vue'
import { takeJsonDraft, rememberJsonDraft } from '../json-session'
const props = defineProps<{ detached?: boolean }>()
const emit = defineEmits<{ back: [] }>()
const input = ref({ key: 0, text: '' }), error = ref('')
const workbench = ref<InstanceType<typeof JsonWorkbench>>()
const restoredDraft = ref(false)
let editRevision = 0, disposed = false
let inputTask = Promise.resolve()
// 独立窗口读取本次传入的内容，应用中心直接读取剪贴板。
function activate(): void {
  if (props.detached) void desktop.record('json-tools').then(result => { if (!disposed && !result.ok) error.value = result.error })
  inputTask = inputTask.then(async () => {
    if (disposed) return
    const revision = editRevision
    if (props.detached) {
      const pending = await desktop.takeJsonInput()
      if (disposed || revision !== editRevision) return
      if (!pending.ok) { error.value = pending.error; return }
      if (pending.data !== null) {
        input.value = { key: input.value.key + 1, text: pending.data }; error.value = ''; return
      }
    }
    if (input.value.key > 0 || editRevision > 0) return
    const value = await desktop.readClipboard()
    if (!disposed && revision === editRevision && value.ok && isClipboardJson(value.data)) {
      input.value = { key: input.value.key + 1, text: value.data }; error.value = ''
    }
  })
}
onMounted(() => {
  if (!props.detached) {
    const draft = takeJsonDraft()
    if (draft !== null) { restoredDraft.value = true; input.value = { key: 1, text: draft }; editRevision++ }
  }
  activate()
})
onBeforeUnmount(() => { if (!props.detached && editRevision > 0) rememberJsonDraft(workbench.value?.getText() ?? '') })
onUnmounted(() => { disposed = true })
async function detach(): Promise<void> {
  try { unwrap(await desktop.openPlugin('json-tools')) } catch (reason) { error.value = (reason as Error).message }
}
</script>

<template>
  <section class="plugin-page json-plugin-page" aria-label="JSON 工具插件">
    <div v-if="!detached" class="plugin-toolbar"><button class="text-button" @click="emit('back')"><ArrowLeft :size="15" />返回应用列表</button><button class="text-button" @click="detach"><ExternalLink :size="14" />独立窗口</button></div>
    <p v-if="error" class="inline-message error" role="alert">{{ error }}</p>
    <JsonWorkbench ref="workbench" :key="input.key" :initial-text="input.text" :initial-dirty="restoredDraft" @edit="editRevision++" />
  </section>
</template>

<style scoped>
.json-plugin-page { display: flex; flex-direction: column; height: calc(100vh - 116px); min-height: 0; }.json-plugin-page .plugin-toolbar { flex-shrink: 0; }.detached-shell .json-plugin-page { height: calc(100vh - 24px); }
</style>
