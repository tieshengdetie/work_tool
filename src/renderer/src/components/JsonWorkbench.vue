<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, watch } from 'vue'
import { AlertCircle, Braces, Check, Clipboard, Copy, Minimize2, Trash2, X } from '@lucide/vue'
import { desktop, unwrap } from '../api'
import { formatJson, jsonTreeValue } from '../json-document'
import JsonTree from './JsonTree.vue'

const props = withDefaults(defineProps<{ initialText?: string; title?: string; closable?: boolean }>(), { initialText: '', title: 'JSON 工具', closable: false })
const emit = defineEmits<{ close: []; edit: [] }>()
const text = ref(''), error = ref(''), mode = ref<'fold' | 'source'>('source')
const tree = ref<unknown>(null), valid = ref(false), copied = ref(false), treeKey = ref(0)
const source = ref<HTMLTextAreaElement>(), gutter = ref<HTMLElement>()
const preview = ref<{ url: string; x: number; y: number } | null>(null)
let copyTimer: ReturnType<typeof setTimeout> | undefined
let pasteRevision = 0
const lineCount = computed(() => text.value.split('\n').length)
function validate(): boolean {
  try { tree.value = jsonTreeValue(text.value); error.value = ''; valid.value = true; return true }
  catch (reason) { valid.value = false; tree.value = null; error.value = text.value.trim() ? `JSON 格式错误：${(reason as Error).message}` : ''; return false }
}
function load(value: string): void {
  pasteRevision++; text.value = value; copied.value = false; preview.value = null; treeKey.value++
  if (validate()) { text.value = formatJson(value); mode.value = 'fold' }
  else mode.value = 'source'
}
watch(() => props.initialText, load, { immediate: true })
function edited(): void { pasteRevision++; copied.value = false; emit('edit'); validate() }
function format(compact = false): void {
  if (!validate()) { mode.value = 'source'; return }
  text.value = formatJson(text.value, compact); mode.value = 'source'; copied.value = false
  void nextTick(syncScroll)
}
function toggleMode(): void {
  if (mode.value === 'fold') mode.value = 'source'
  else if (validate()) { mode.value = 'fold'; treeKey.value++ }
}
async function paste(): Promise<void> {
  emit('edit')
  const revision = ++pasteRevision
  try { const value = unwrap(await desktop.readClipboard()); if (revision === pasteRevision) load(value) }
  catch (reason) { if (revision === pasteRevision) error.value = (reason as Error).message }
}
async function copy(): Promise<void> {
  try {
    await navigator.clipboard.writeText(text.value)
    copied.value = true; clearTimeout(copyTimer); copyTimer = setTimeout(() => { copied.value = false }, 1500)
  } catch { error.value = '复制失败，请检查剪贴板权限。' }
}
function clear(): void { emit('edit'); load(''); void nextTick(() => source.value?.focus()) }
function syncScroll(): void { if (gutter.value && source.value) gutter.value.scrollTop = source.value.scrollTop }
function keydown(event: KeyboardEvent): void {
  if (event.isComposing) return
  if (event.altKey && event.key.toLowerCase() === 'f') { event.preventDefault(); format() }
  if (event.key === 'Escape' && props.closable) { event.preventDefault(); event.stopPropagation(); emit('close') }
}
function showPreview(event: MouseEvent, value: unknown): void {
  if (typeof value === 'string') preview.value = { url: value, x: Math.max(10, Math.min(event.clientX + 16, window.innerWidth - 370)), y: Math.max(10, Math.min(event.clientY + 12, window.innerHeight - 280)) }
}
onUnmounted(() => { pasteRevision++; clearTimeout(copyTimer) })
</script>

<template>
  <section class="json-workbench" aria-label="JSON 编辑器" :aria-description="title" @keydown="keydown">
    <div class="workbench-toolbar"><button class="workbench-tool primary-tool" @click="format()"><Braces :size="15" />格式化<kbd>Alt + F</kbd></button><button class="workbench-tool" @click="format(true)"><Minimize2 :size="15" />压缩</button><button class="workbench-tool" :disabled="!text" @click="copy"><Check v-if="copied" :size="15" /><Copy v-else :size="15" />{{ copied ? '已复制' : '复制 JSON' }}</button><button class="workbench-tool" @click="toggleMode">{{ mode === 'fold' ? '编辑源文本' : '查看折叠' }}</button><div class="workbench-toolbar-end"><button class="workbench-tool" @click="paste"><Clipboard :size="14" />粘贴剪贴板</button><button class="workbench-tool" :disabled="!text" @click="clear"><Trash2 :size="14" />清空</button><button v-if="closable" class="icon-button workbench-close" aria-label="关闭 JSON 编辑器" title="关闭 JSON 编辑器（Esc）" @click="emit('close')"><X :size="18" /></button></div></div>
    <div class="workbench-body"><div v-if="mode === 'fold' && valid" class="workbench-fold"><JsonTree :key="treeKey" :value="tree" @preview="showPreview" @leave="preview = null" /></div><div v-else class="workbench-source"><div ref="gutter" class="workbench-line-numbers" aria-hidden="true"><span v-for="line in lineCount" :key="line">{{ line }}</span></div><textarea ref="source" v-model="text" class="workbench-input" aria-label="JSON 源文本" placeholder="在这里粘贴或输入 JSON…" spellcheck="false" wrap="off" @input="edited" @scroll="syncScroll" /></div></div>
    <p v-if="error" class="workbench-error" role="alert"><AlertCircle :size="14" />{{ error }}</p>
    <footer class="workbench-footer"><span>{{ mode === 'fold' ? '点击行号或箭头折叠节点' : '源文本可直接编辑' }}</span><span>{{ valid ? '有效 JSON' : text.trim() ? '待修正' : '粘贴 JSON 开始' }} · {{ text.length.toLocaleString() }} 字符 · {{ lineCount.toLocaleString() }} 行</span></footer>
    <div v-if="preview" class="workbench-image-preview" :style="{ left: `${preview.x}px`, top: `${preview.y}px` }"><img :src="preview.url" alt="JSON 图片预览" referrerpolicy="no-referrer" /></div>
  </section>
</template>

<style scoped>
.json-workbench { display: flex; flex: 1; min-height: 0; flex-direction: column; overflow: hidden; border: 1px solid #d9dfea; border-radius: 9px; background: #fff; color: #353c4c; }
.workbench-toolbar { display: flex; align-items: center; flex-wrap: wrap; flex-shrink: 0; gap: 4px; padding: 8px 12px; border-bottom: 1px solid #e8ebf1; }.workbench-tool { display: inline-flex; align-items: center; gap: 5px; padding: 6px 8px; border: 1px solid transparent; border-radius: 5px; font-size: 12px; color: #66718a; }.workbench-tool:hover:not(:disabled) { color: #4055ab; background: #f0f3fc; }.primary-tool { background: #edf2ff; border-color: #dce4fa; color: #4562ae; }.workbench-tool kbd { font-size: 10px; color: #8c99b5; margin-left: 4px; }.workbench-toolbar-end { display: flex; gap: 4px; margin-left: auto; }
.workbench-close { margin-left: 6px; border-left: 1px solid #e8ebf1; border-radius: 0; }
.workbench-body { display: flex; flex: 1; min-height: 0; overflow: hidden; }.workbench-fold { flex: 1; min-width: 0; overflow: auto; padding-bottom: 28px; }.workbench-source { display: flex; flex: 1; min-height: 0; min-width: 0; }.workbench-line-numbers { flex-shrink: 0; width: 48px; padding: 12px 10px 12px 0; overflow: hidden; color: #a0a8b6; background: #fafbfc; border-right: 1px solid #edf0f5; text-align: right; font: 13px/24px Consolas, 'SFMono-Regular', monospace; user-select: none; }.workbench-line-numbers span { display: block; height: 24px; }.workbench-input { flex: 1; min-width: 0; min-height: 0; resize: none; padding: 12px 16px; border: 0; border-radius: 0; outline: 0; box-shadow: none; background: #fff; color: #354359; font: 13px/24px Consolas, 'SFMono-Regular', monospace; tab-size: 2; white-space: pre; }.workbench-input:focus { box-shadow: none; }.workbench-input::placeholder { color: #a2acbc; }
.workbench-error { display: flex; align-items: flex-start; gap: 7px; flex-shrink: 0; max-height: 100px; overflow: auto; padding: 9px 14px; color: #af5d54; background: #fff5f3; border-top: 1px solid #f0ded9; font-size: 12px; line-height: 1.7; }.workbench-error > svg { margin-top: 3px; }.workbench-footer { display: flex; justify-content: space-between; gap: 10px; padding: 7px 14px; border-top: 1px solid #e9edf3; font-size: 11px; color: #9aa3b3; background: #fcfdff; flex-shrink: 0; }.workbench-image-preview { position: fixed; z-index: 100; width: 350px; height: 260px; padding: 8px; border: 1px solid #dce2ed; border-radius: 7px; background: #fff; box-shadow: 0 10px 32px #1b2d4a2a; pointer-events: none; }.workbench-image-preview img { width: 100%; height: 100%; object-fit: contain; }
@media (max-width: 650px) { .workbench-tool kbd { display: none; }.workbench-toolbar-end { margin-left: 0; } }
</style>
