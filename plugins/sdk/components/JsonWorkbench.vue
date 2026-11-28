<script setup lang="ts">
import { clipboard, unwrap as unwrapClipboard } from '../index'
import { computed, nextTick, onDeactivated, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { AlertCircle, Braces, ChevronDown, ChevronUp, Check, Clipboard, Copy, Minimize2, ScanLine, Search, Trash2, X } from '@lucide/vue'
import { desktop, unwrap } from '../desktop'
import { formatJson, jsonTreeText, jsonTreeValue } from '../json-document'
import JsonTree from './JsonTree.vue'
import JsonImagePreview from './JsonImagePreview.vue'
import JsonSearchHighlights from './JsonSearchHighlights.vue'
import { registerJsonEditor } from '../json-session'
import { searchJson, type SearchScope, type TextRange } from '../json-search'

const props = withDefaults(defineProps<{ initialText?: string; title?: string; closable?: boolean; initialDirty?: boolean; searchable?: boolean }>(), { initialText: '', title: 'JSON 工具', closable: false, initialDirty: false, searchable: false })
const emit = defineEmits<{ close: []; edit: [] }>()
const text = ref(''), error = ref('')
const dirty = ref(props.initialDirty)
const stopGuard = registerJsonEditor(() => dirty.value && Boolean(text.value.trim()))
defineExpose({ getText: () => text.value, openSearch })
const tree = ref<unknown>(null), valid = ref(false), copied = ref(false), treeKey = ref(0)
const source = ref<HTMLTextAreaElement>(), gutter = ref<HTMLElement>()
const workbench = ref<HTMLElement>(), treePane = ref<HTMLElement>(), mirror = ref<HTMLElement>()
const treeEditor = ref<InstanceType<typeof JsonTree>>()
const searchInput = ref<HTMLInputElement>()
const searchOpen = ref(false), query = ref(''), currentMatch = ref(0)
const caseSensitive = ref(false), wholeWord = ref(false), regex = ref(false), selectionOnly = ref(false)
const selection = shallowRef<SearchScope>()
const sourceId = 'source'
const sourceText = computed(() => text.value.replace(/\r\n?/g, '\n'))
const searchShortcut = /Mac/.test(navigator.platform) ? 'Cmd + F' : 'Ctrl + F'
let editorFocus: HTMLElement | null = null
const results = computed(() => {
  const activeQuery = searchOpen.value ? query.value : ''
  const targets = !activeQuery ? [] : valid.value
    ? treeEditor.value?.searchTargets ?? []
    : [{ id: sourceId, text: sourceText.value }]
  return searchJson(activeQuery, { caseSensitive: caseSensitive.value, wholeWord: wholeWord.value, regex: regex.value }, targets, selectionOnly.value ? selection.value : undefined)
})
const sourceMatches = computed(() => results.value.byTarget.get(sourceId))
const searchStatus = computed(() => {
  if (results.value.error) return results.value.error
  if (!query.value) return ''
  const count = results.value.matches.length
  return count ? (currentMatch.value + 1) + ' / ' + count : '无匹配结果'
})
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
  resetSearchScope()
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
function syncScroll(): void {
  if (!source.value) return
  if (gutter.value) gutter.value.scrollTop = source.value.scrollTop
  if (mirror.value) {
    mirror.value.style.setProperty('--source-x', -source.value.scrollLeft + 'px')
    mirror.value.style.setProperty('--source-y', -source.value.scrollTop + 'px')
  }
}

function resetSearchScope(): void {
  selection.value = undefined
  selectionOnly.value = false
}

function captureSearchScope(): void {
  const ranges = new Map<string, TextRange>()
  if (source.value) {
    const { selectionStart: start, selectionEnd: end } = source.value
    if (start !== end) ranges.set(sourceId, { start, end })
  } else {
    const selected = window.getSelection()
    if (selected?.rangeCount && !selected.isCollapsed) {
      const range = selected.getRangeAt(0)
      treePane.value?.querySelectorAll<HTMLElement>('[data-search-token]').forEach(token => {
        if (!range.intersectsNode(token)) return
        const offsets = document.createRange()
        offsets.selectNodeContents(token)
        const length = offsets.toString().length
        const offsetAt = (node: Node, offset: number) => {
          if (!token.contains(node)) return undefined
          offsets.setEnd(node, offset)
          return offsets.toString().length
        }
        const start = offsetAt(range.startContainer, range.startOffset) ?? 0
        const end = offsetAt(range.endContainer, range.endOffset) ?? length
        if (start < end) ranges.set(token.dataset.searchToken!, { start, end })
      })
    }
  }
  selection.value = ranges.size ? ranges : undefined
}

async function openSearch(): Promise<void> {
  if (!searchOpen.value) {
    const focused = document.activeElement
    editorFocus = focused instanceof HTMLElement && (focused === source.value || treePane.value?.contains(focused)) ? focused : null
    captureSearchScope()
    preview.value = null
    searchOpen.value = true
  }
  await nextTick()
  searchInput.value?.focus()
  searchInput.value?.select()
}

function closeSearch(restoreFocus: boolean): void {
  searchOpen.value = false
  query.value = ''
  resetSearchScope()
  const previous = editorFocus
  editorFocus = null
  if (restoreFocus) {
    void nextTick(() => {
      if (!searchOpen.value) (previous?.isConnected ? previous : source.value ?? treePane.value)?.focus({ preventScroll: true })
    })
  }
}

async function revealMatch(): Promise<void> {
  const match = results.value.matches[currentMatch.value]
  if (match?.target.path) treeEditor.value?.revealPath(match.target.path)
  await nextTick()
  syncScroll()
  if (!match || match !== results.value.matches[currentMatch.value]) return
  const marker = workbench.value?.querySelector<HTMLElement>('[data-search-match="' + match.index + '"]')
  if (valid.value) {
    marker?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  } else if (marker && source.value) {
    const bounds = source.value.getBoundingClientRect()
    const hit = marker.getClientRects()[0]
    if (!hit) return
    const scrollTop = hit.top < bounds.top || hit.bottom > bounds.top + source.value.clientHeight
      ? hit.top - bounds.top - source.value.clientHeight / 2 : 0
    const scrollLeft = hit.left < bounds.left || hit.right > bounds.left + source.value.clientWidth
      ? hit.left - bounds.left - source.value.clientWidth / 2 : 0
    source.value.scrollBy(scrollLeft, scrollTop)
    syncScroll()
  }
}

function moveMatch(direction: number): void {
  const count = results.value.matches.length
  if (!count) return
  currentMatch.value = (currentMatch.value + direction + count) % count
  void revealMatch()
}

watch(valid, resetSearchScope)
watch(results, () => {
  currentMatch.value = 0
  void revealMatch()
})

function searchKeydown(event: KeyboardEvent): void {
  if (!props.searchable || !workbench.value?.isConnected || event.defaultPrevented || event.isComposing) return
  const target = event.target
  if (target instanceof HTMLElement && target !== document.body && target !== document.documentElement && !workbench.value.contains(target)) return
  if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'f') {
    event.preventDefault()
    event.stopPropagation()
    void openSearch()
  } else if (event.key === 'Escape' && searchOpen.value) {
    event.preventDefault()
    event.stopPropagation()
    closeSearch(true)
  }
}

function searchEnter(event: KeyboardEvent): void {
  if (event.isComposing) return
  event.preventDefault()
  moveMatch(event.shiftKey ? -1 : 1)
}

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
onMounted(() => {
  if (props.searchable) window.addEventListener('keydown', searchKeydown, true)
})
onUnmounted(() => {
  window.removeEventListener('keydown', searchKeydown, true)
  stopGuard(); pasteRevision++; clearTimeout(copyTimer)
})
onDeactivated(() => { preview.value = null; clearTimeout(copyTimer); copied.value = false; closeSearch(false) })
</script>

<template>
  <section ref="workbench" class="json-workbench" aria-label="JSON 编辑器" :aria-description="title" @keydown="keydown">
    <div class="workbench-toolbar">
      <button class="workbench-tool primary-tool" @click="format()"><Braces :size="15" />格式化<kbd>Alt + F</kbd></button>
      <button class="workbench-tool" @click="format(true)"><Minimize2 :size="15" />压缩</button>
      <button class="workbench-tool" :disabled="!text" @click="copy"><Check v-if="copied" :size="15" /><Copy v-else :size="15" />{{ copied ? '已复制' : '复制 JSON' }}</button>
      <button v-if="searchable" class="workbench-tool" :class="{ 'primary-tool': searchOpen }" :aria-expanded="searchOpen" :title="'查找（' + searchShortcut + '）'" @mousedown.prevent @click="openSearch"><Search :size="15" />查找</button>
      <div class="workbench-toolbar-end">
        <button class="workbench-tool" @click="paste"><Clipboard :size="14" />粘贴剪贴板</button>
        <button class="workbench-tool" :disabled="!text" @click="clear"><Trash2 :size="14" />清空</button>
        <button v-if="closable" class="icon-button workbench-close" aria-label="关闭 JSON 编辑器" title="关闭 JSON 编辑器（Esc）" @click="emit('close')"><X :size="18" /></button>
      </div>
    </div>
    <div v-if="searchOpen" class="search-dock">
      <div class="search-panel" role="search" aria-label="编辑器内查找">
        <div class="search-field">
          <input ref="searchInput" v-model="query" type="text" placeholder="查找" aria-label="查找内容" :aria-invalid="!!results.error" spellcheck="false" autocomplete="off" @keydown.enter="searchEnter" />
          <button class="icon-button" :class="{ active: caseSensitive }" aria-label="区分大小写" title="区分大小写" :aria-pressed="caseSensitive" @mousedown.prevent @click="caseSensitive = !caseSensitive">Aa</button>
          <button class="icon-button whole-word" :class="{ active: wholeWord }" aria-label="全词匹配" title="全词匹配" :aria-pressed="wholeWord" @mousedown.prevent @click="wholeWord = !wholeWord">ab</button>
          <button class="icon-button" :class="{ active: regex }" aria-label="正则表达式" title="正则表达式" :aria-pressed="regex" @mousedown.prevent @click="regex = !regex">.*</button>
        </div>
        <span class="search-status" :class="{ 'search-error': results.error }" role="status">{{ searchStatus }}</span>
        <div class="search-actions">
          <button class="icon-button" :class="{ active: selectionOnly }" aria-label="选区内查找" :title="selection ? '选区内查找' : '打开查找前先在编辑器中选择文本'" :aria-pressed="selectionOnly" :disabled="!selection" @mousedown.prevent @click="selectionOnly = !selectionOnly"><ScanLine :size="15" /></button>
          <button class="icon-button" aria-label="上一处" title="上一处（Shift + Enter）" :disabled="!results.matches.length" @mousedown.prevent @click="moveMatch(-1)"><ChevronUp :size="16" /></button>
          <button class="icon-button" aria-label="下一处" title="下一处（Enter）" :disabled="!results.matches.length" @mousedown.prevent @click="moveMatch(1)"><ChevronDown :size="16" /></button>
          <button class="icon-button" aria-label="关闭查找" title="关闭查找（Esc）" @click="closeSearch(true)"><X :size="16" /></button>
        </div>
      </div>
    </div>
    <div class="workbench-body">
      <section v-if="valid" ref="treePane" class="workbench-tree" aria-label="可折叠 JSON 编辑器" :tabindex="searchable ? -1 : undefined">
        <header class="pane-heading"><span>JSON 编辑器</span><small>点击行号折叠，直接修改值；字段末尾回车新增字段</small></header>
        <JsonTree ref="treeEditor" :key="treeKey" :value="tree" editable :search-matches="searchOpen ? results.byTarget : undefined" :current-match="currentMatch" @edit="editValue" @add="addField" @rename="renameField" @preview="showPreview" @leave="preview = null" />
      </section>
      <section v-else class="invalid-source" aria-label="JSON 源文本编辑">
        <header class="pane-heading"><span>编辑 JSON</span><small>修正格式后自动恢复折叠编辑</small></header>
        <div class="source-editor">
          <div ref="gutter" class="workbench-line-numbers" aria-hidden="true"><span v-for="line in lineCount" :key="line">{{ line }}</span></div>
          <div class="source-field">
            <div v-if="sourceMatches" ref="mirror" class="source-mirror" aria-hidden="true"><JsonSearchHighlights :text="sourceText" :matches="sourceMatches" :current="currentMatch" /></div>
            <textarea ref="source" v-model="text" class="workbench-input" :class="{ 'has-highlights': sourceMatches }" aria-label="JSON 源文本" placeholder="在这里粘贴或输入 JSON…" spellcheck="false" wrap="off" @input="edited" @scroll="syncScroll" />
          </div>
        </div>
      </section>
    </div>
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
.search-dock {
  display: flex;
  justify-content: flex-end;
  flex-shrink: 0;
  padding: 4px 8px;
  background: #fbfcfe;
  border-bottom: 1px solid #edf0f5;
}
.search-panel {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 4px 8px;
  max-width: 100%;
  font-size: 12px;
}
.search-field {
  display: flex;
  align-items: center;
  flex: 1 1 185px;
  min-width: 0;
  padding: 2px;
  border: 1px solid #d9dfea;
  border-radius: 5px;
  background: #fff;
}
.search-field:focus-within { border-color: #8aa4d6; }
.search-field input {
  flex: 1;
  min-width: 0;
  width: 116px;
  padding: 3px 6px;
  border: 0;
  box-shadow: none;
  background: transparent;
}
.search-status { min-width: 48px; text-align: center; color: #66718a; font-variant-numeric: tabular-nums; }
.search-error { color: #af5d54; }
.search-actions { display: flex; gap: 2px; }
.search-panel .icon-button { width: 25px; height: 24px; padding: 2px; }
.search-panel .whole-word { text-decoration: underline; text-underline-offset: 3px; }
.invalid-source { display: flex; flex-direction: column; }
.invalid-source .pane-heading { flex-shrink: 0; }
.source-field { display: flex; position: relative; flex: 1; min-width: 0; }
.source-mirror {
  position: absolute;
  inset: 0;
  padding: 12px 16px;
  overflow: hidden;
  font: 13px/24px Consolas, 'SFMono-Regular', monospace;
  tab-size: 2;
  white-space: pre;
  pointer-events: none;
}
.source-mirror > .json-search-highlights { display: block; transform: translate(var(--source-x, 0px), var(--source-y, 0px)); }
.source-mirror > .json-search-highlights::after { content: '\200b'; }
.workbench-input.has-highlights { position: relative; background: transparent; }
@media (max-width: 850px) { .workbench-body { flex-direction: column; overflow: auto; }.workbench-fold, .workbench-source { flex: 1 0 300px; border-right: 0; border-bottom: 1px solid #e3e8f0; }.workbench-source.source-only { flex-basis: 300px; } }
@media (max-width: 650px) { .workbench-tool kbd { display: none; }.workbench-toolbar-end { margin-left: 0; } }
</style>
