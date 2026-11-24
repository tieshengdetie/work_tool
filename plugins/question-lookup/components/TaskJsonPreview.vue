<script setup lang="ts">
import { clipboard, unwrap as unwrapClipboard } from '../../sdk/index'
import { onDeactivated, onUnmounted, ref, watch } from 'vue'
import { Check, Copy } from '@lucide/vue'
import JsonTree from '../../sdk/components/JsonTree.vue'
import JsonImagePreview from '../../sdk/components/JsonImagePreview.vue'

const props = withDefaults(defineProps<{ value: unknown; title?: string; active?: boolean }>(), { title: '完整 JSON', active: true })
const copied = ref(false), error = ref('')
const preview = ref<{ url: string; x: number; y: number } | null>(null)
let timer: ReturnType<typeof setTimeout> | undefined
let revision = 0
function reset(): void { revision++; copied.value = false; error.value = ''; preview.value = null; clearTimeout(timer) }
watch(() => [props.value, props.active], reset)
async function copy(): Promise<void> {
  const ticket = revision
  try {
    unwrapClipboard(await clipboard.write(JSON.stringify(props.value, null, 2)))
    if (ticket !== revision) return
    copied.value = true; clearTimeout(timer); timer = setTimeout(() => { copied.value = false }, 1500)
  } catch { if (ticket === revision) error.value = '复制失败，请检查剪贴板权限。' }
}
function image(event: MouseEvent, value: unknown): void {
  if (props.active && typeof value === 'string') preview.value = { url: value, x: event.clientX, y: event.clientY }
}
onDeactivated(reset)
onUnmounted(reset)
</script>

<template>
  <section class="task-json" :aria-label="title">
    <div class="json-toolbar"><span>{{ title }}</span><button class="text-button" @click="copy"><Check v-if="copied" :size="14" /><Copy v-else :size="14" />{{ copied ? '已复制' : '复制 JSON' }}</button></div>
    <div class="json-content"><JsonTree :value="value" wrap @preview="image" @leave="preview = null" /></div>
    <p v-if="error" class="copy-error" role="alert">{{ error }}</p>
    <JsonImagePreview v-if="preview && active" :key="preview.url" :url="preview.url" :x="preview.x" :y="preview.y" />
  </section>
</template>

<style scoped>
.task-json { min-width: 0; border: 1px solid #e0e5ee; border-radius: 7px; background: #fff; overflow: hidden; }
.json-toolbar { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 8px 14px; background: #f8f9fc; border-bottom: 1px solid #e8ecf3; font-size: 12px; color: #6d7891; }
.json-content { overflow: auto; max-height: 65vh; padding: 10px 0; user-select: text; }
.copy-error { padding: 8px 14px; font-size: 12px; color: #b14f48; }
</style>
