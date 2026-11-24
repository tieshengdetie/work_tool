<script setup lang="ts">
import { clipboard, unwrap as unwrapClipboard } from '../index'
import { computed, nextTick, onDeactivated, onUnmounted, ref, watch } from 'vue'
import { AlertCircle, Braces, Check, Clipboard, Copy, Minimize2, Trash2, X } from '@lucide/vue'
import { desktop, unwrap } from '../desktop'
import { formatJson, jsonTreeText, jsonTreeValue } from '../json-document'
import JsonTree from './JsonTree.vue'
import JsonImagePreview from './JsonImagePreview.vue'
import { registerJsonEditor } from '../json-session'

const props = withDefaults(defineProps<{ initialText?: string; title?: string; closable?: boolean; initialDirty?: boolean }>(), { initialText: '', title: 'JSON 工具', closable: false, initialDirty: false })
const emit = defineEmits<{ close: []; edit: [] }>()
const text = ref(''), error = ref('')
const dirty = ref(props.initialDirty)
const stopGuard = registerJsonEditor(() => dirty.value && Boolean(text.value.trim()))
defineExpose({ getText: () => text.value })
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
  if (validate()) text.value = formatJson(value)
}
watch(() => props.initialText, load, { immediate: true })
function edited(): void { pasteRevision++; copied.value = false; dirty.value = true; emit('edit'); validate() }
function format(compact = false): void {
  preview.value = null
  if (!validate()) return
  text.value = formatJson(text.value, compact); copied.value = false
}
async function paste(): Promise<void> {
  dirty.value = true
  emit('edit')
  const revision = ++pasteRevision
  try { const value = unwrap(await desktop.readClipboard()); if (revision === pasteRevision) load(value) }
  catch (reason) { if (revision === pasteRevision) error.value = (reason as Error).message }
}
async function copy(): Promise<void> {
  try {
    unwrapClipboard(await clipboard.write(text.value))
    copied.value = true; clearTimeout(copyTimer); copyTimer = setTimeout(() => { copied.value = false }, 1500)
  } catch { error.value = '复制失败，请检查剪贴板权限。' }
}
function clear(): void { emit('edit'); load(''); void nextTick(() => source.value?.focus()) }
function syncScroll(): void { if (gutter.value && source.value) gutter.value.scrollTop = source.value.scrollTop }

function setAtPath(root: unknown, path: string[], value: unknown): void {
  if (!path.length) { tree.value = value; return }
  let current: any = root
  path.slice(0, -1).forEach(key => { current = current[key] })
  current[path[path.length - 1]] = value
}
function getAtPath(root: unknown, path: string[]): any {
  let current: any = root
  path.forEach(key => { current = current?.[key] })
  return current
}
function commitTree(): void { dirty.value = true; text.value = formatJson(jsonTreeText(tree.value)); emit('edit'); validate() }
function editValue(path: string[], raw: string, _type: string): void {
  let value: unknown
  try {
    value = jsonTreeValue(raw)
    setAtPath(tree.value, path, value)
    commitTree()
  } catch (reason) { error.value = `JSON 格式错误：${(reason as Error).message}` }
}
function parseFieldName(raw: string): string {
  const source = raw.trim()
  if (!source) throw new Error('字段名不能为空')
  try {
    const parsed = jsonTreeValue(source)
    if (typeof parsed === 'string') return parsed
  } catch { /* 允许直接输入未加引号的字段名 */ }
  return source
}
function addField(path: string[], rawKey: string, rawValue: string): void {
  try {
    const target = getAtPath(tree.value, path)
    if (!target || typeof target !== 'object' || Array.isArray(target)) throw new Error('只能在对象中新增字段')
    const key = parseFieldName(rawKey)
    if (Object.prototype.hasOwnProperty.call(target, key)) throw new Error(`字段“${key}”已存在`)
    target[key] = jsonTreeValue(rawValue)
    commitTree()
  } catch (reason) { error.value = `JSON 格式错误：${(reason as Error).message}` }
}
function renameField(path: string[], raw: string): void {
  try {
    if (!path.length) return
    const target = getAtPath(tree.value, path.slice(0, -1))
    const oldKey = path[path.length - 1], key = parseFieldName(raw)
    if (!target || typeof target !== 'object' || Array.isArray(target)) throw new Error('字段位置无效')
    if (key !== oldKey && Object.prototype.hasOwnProperty.call(target, key)) throw new Error(`字段“${key}”已存在`)
    if (key !== oldKey) { target[key] = target[oldKey]; delete target[oldKey] }
    commitTree()
  } catch (reason) { error.value = `JSON 格式错误：${(reason as Error).message}` }
}
function keydown(event: KeyboardEvent): void {
  if (event.isComposing) return
  if (event.altKey && event.key.toLowerCase() === 'f') { event.preventDefault(); format() }
  if (event.key === 'Escape' && props.closable) { event.preventDefault(); event.stopPropagation(); emit('close') }
}
function showPreview(event: MouseEvent, value: unknown): void {
  if (typeof value === 'string') preview.value = { url: value, x: event.clientX, y: event.clientY }
}
onUnmounted(() => { stopGuard(); pasteRevision++; clearTimeout(copyTimer) })
onDeactivated(() => { preview.value = null; clearTimeout(copyTimer); copied.value = false })
</script>

<template>
  <section class="json-workbench" aria-label="JSON 编辑器" :aria-description="title" @keydown="keydown">
    <div class="workbench-toolbar"><button class="workbench-tool primary-tool" @click="format()"><Braces :size="15" />格式化<kbd>Alt + F</kbd></button><button class="workbench-tool" @click="format(true)"><Minimize2 :size="15" />压缩</button><button class="workbench-tool" :disabled="!text" @click="copy"><Check v-if="copied" :size="15" /><Copy v-else :size="15" />{{ copied ? '已复制' : '复制 JSON' }}</button><div class="workbench-toolbar-end"><button class="workbench-tool" @click="paste"><Clipboard :size="14" />粘贴剪贴板</button><button class="workbench-tool" :disabled="!text" @click="clear"><Trash2 :size="14" />清空</button><button v-if="closable" class="icon-button workbench-close" aria-label="关闭 JSON 编辑器" title="关闭 JSON 编辑器（Esc）" @click="emit('close')"><X :size="18" /></button></div></div>
    <div class="workbench-body"><section v-if="valid" class="workbench-tree" aria-label="可折叠 JSON 编辑器"><header class="pane-heading"><span>JSON 编辑器</span><small>点击行号折叠，直接修改值；字段末尾回车新增字段</small></header><JsonTree :key="treeKey" :value="tree" editable @edit="editValue" @add="addField" @rename="renameField" @preview="showPreview" @leave="preview = null" /></section><section v-else class="invalid-source" aria-label="JSON 源文本编辑"><header class="pane-heading"><span>编辑 JSON</span><small>修正格式后自动恢复折叠编辑</small></header><div class="source-editor"><div ref="gutter" class="workbench-line-numbers" aria-hidden="true"><span v-for="line in lineCount" :key="line">{{ line }}</span></div><textarea ref="source" v-model="text" class="workbench-input" aria-label="JSON 源文本" placeholder="在这里粘贴或输入 JSON…" spellcheck="false" wrap="off" @input="edited" @scroll="syncScroll" /></div></section></div>
    <p v-if="error" class="workbench-error" role="alert"><AlertCircle :size="14" />{{ error }}</p>
    <footer class="workbench-footer"><span>{{ valid ? '点击行号折叠，直接修改字段值' : 'JSON 格式不正确，请按提示修正' }}</span><span>{{ valid ? '有效 JSON' : text.trim() ? '待修正' : '粘贴 JSON 开始' }} · {{ text.length.toLocaleString() }} 字符 · {{ lineCount.toLocaleString() }} 行</span></footer>
    <JsonImagePreview v-if="preview" :key="preview.url" :url="preview.url" :x="preview.x" :y="preview.y" />
  </section>
</template>

<style scoped>
.json-workbench { display: flex; flex: 1; min-height: 0; flex-direction: column; overflow: hidden; border: 1px solid #d9dfea; border-radius: 9px; background: #fff; color: #353c4c; }
.workbench-toolbar { display: flex; align-items: center; flex-wrap: wrap; flex-shrink: 0; gap: 4px; padding: 8px 12px; border-bottom: 1px solid #e8ebf1; }.workbench-tool { display: inline-flex; align-items: center; gap: 5px; padding: 6px 8px; border: 1px solid transparent; border-radius: 5px; font-size: 12px; color: #66718a; }.workbench-tool:hover:not(:disabled) { color: #4055ab; background: #f0f3fc; }.primary-tool { background: #edf2ff; border-color: #dce4fa; color: #4562ae; }.workbench-tool kbd { font-size: 10px; color: #8c99b5; margin-left: 4px; }.workbench-toolbar-end { display: flex; gap: 4px; margin-left: auto; }
.workbench-close { margin-left: 6px; border-left: 1px solid #e8ebf1; border-radius: 0; }
.workbench-body { display: flex; flex: 1; min-height: 0; overflow: hidden; }.workbench-tree, .invalid-source { flex: 1; min-width: 0; min-height: 0; overflow: hidden; }.workbench-tree { overflow: auto; padding-bottom: 28px; }.pane-heading { display: flex; align-items: center; justify-content: space-between; gap: 8px; height: 31px; padding: 0 12px; border-bottom: 1px solid #edf0f5; background: #fbfcfe; color: #59677e; font-size: 11px; }.pane-heading small { color: #99a4b4; font-size: 10px; }.source-editor { display: flex; flex: 1; min-height: 0; min-width: 0; }.workbench-line-numbers { flex-shrink: 0; width: 48px; padding: 12px 10px 12px 0; overflow: hidden; color: #a0a8b6; background: #fafbfc; border-right: 1px solid #edf0f5; text-align: right; font: 13px/24px Consolas, 'SFMono-Regular', monospace; user-select: none; }.workbench-line-numbers span { display: block; height: 24px; }.workbench-input { flex: 1; min-width: 0; min-height: 0; resize: none; padding: 12px 16px; border: 0; border-radius: 0; outline: 0; box-shadow: none; background: #fff; color: #354359; font: 13px/24px Consolas, 'SFMono-Regular', monospace; tab-size: 2; white-space: pre; }.workbench-input:focus { box-shadow: none; }.workbench-input::placeholder { color: #a2acbc; }
.workbench-error { display: flex; align-items: flex-start; gap: 7px; flex-shrink: 0; max-height: 100px; overflow: auto; padding: 9px 14px; color: #af5d54; background: #fff5f3; border-top: 1px solid #f0ded9; font-size: 12px; line-height: 1.7; }.workbench-error > svg { margin-top: 3px; }.workbench-footer { display: flex; justify-content: space-between; gap: 10px; padding: 7px 14px; border-top: 1px solid #e9edf3; font-size: 11px; color: #9aa3b3; background: #fcfdff; flex-shrink: 0; }
@media (max-width: 850px) { .workbench-body { flex-direction: column; overflow: auto; }.workbench-fold, .workbench-source { flex: 1 0 300px; border-right: 0; border-bottom: 1px solid #e3e8f0; }.workbench-source.source-only { flex-basis: 300px; } }
@media (max-width: 650px) { .workbench-tool kbd { display: none; }.workbench-toolbar-end { margin-left: 0; } }
</style>
