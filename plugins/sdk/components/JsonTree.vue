<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref } from 'vue'
import { Check, ChevronDown, ChevronRight, Copy } from '@lucide/vue'
import { clipboard, unwrap as unwrapClipboard } from '../index'
import { JsonNumber } from '../json-document'
import { buildJsonLines, formatJsonValue, primitiveJsonText, serializeSelectedJsonLines, type JsonLine, type SelectedLineSlice } from '../json-tree'
import type { SearchMatch, SearchTarget } from '../json-search'
import JsonSearchHighlights from './JsonSearchHighlights.vue'

const props = defineProps<{
  value: unknown
  wrap?: boolean
  editable?: boolean
  searchMatches?: ReadonlyMap<string, SearchMatch[]>
  currentMatch?: number
}>()
const emit = defineEmits<{
  preview: [event: MouseEvent, value: unknown, key: string]
  leave: []
  edit: [path: string[], raw: string]
  add: [path: string[], rawKey: string, rawValue: string]
  rename: [path: string[], raw: string]
  copyError: [message: string]
}>()

const editorRoot = ref<HTMLElement>()
const collapsedPaths = ref(new Set<string>())
const pending = ref<{ afterPath: string[]; parentPath: string[]; depth: number } | null>(null)
const editingToken = ref<string | null>(null)
const copiedNodeId = ref<string | null>(null)
let copiedTimer: ReturnType<typeof setTimeout> | undefined
let foldPointerDown: { x: number; y: number } | null = null

const lines = computed(() => buildJsonLines(props.value, collapsedPaths.value))

function tokenId(line: JsonLine, kind: 'key' | 'value'): string {
  return JSON.stringify([kind, ...(line.path ?? [])])
}

const searchTargets = computed(() => {
  const targets: SearchTarget[] = []
  for (const line of buildJsonLines(props.value)) {
    if (line.label !== undefined) targets.push({ id: tokenId(line, 'key'), text: JSON.stringify(line.label), path: line.path })
    if (line.kind === 'primitive') targets.push({ id: tokenId(line, 'value'), text: primitiveJsonText(line.value), path: line.path })
  }
  return targets
})

function revealPath(path: string[]): void {
  const next = new Set(collapsedPaths.value)
  for (let depth = 0; depth < path.length; depth++) next.delete(JSON.stringify(path.slice(0, depth)))
  if (next.size !== collapsedPaths.value.size) collapsedPaths.value = next
}

function toggleSecondLevel() {
  collapsedPaths.value = collapsedPaths.value.size ? new Set() : new Set(
    lines.value.flatMap(line => line.depth === 1 && line.nodeId ? [line.nodeId] : [])
  )
}
const hasFolds = computed(() => collapsedPaths.value.size > 0)
const canFold = computed(() => lines.value.some(line => line.depth === 1 && line.nodeId))
defineExpose({ searchTargets, revealPath, toggleSecondLevel, hasFolds, canFold })

function toggle(path: string): void {
  const next = new Set(collapsedPaths.value)
  if (next.has(path)) next.delete(path)
  else next.add(path)
  collapsedPaths.value = next
}

function onFoldMouseDown(event: MouseEvent): void {
  foldPointerDown = { x: event.clientX, y: event.clientY }
}

function onFoldPillClick(event: MouseEvent, nodeId?: string): void {
  if (!nodeId) return
  if (event.detail > 0 && foldPointerDown) {
    const moved = Math.hypot(event.clientX - foldPointerDown.x, event.clientY - foldPointerDown.y)
    if (moved > 4 && !window.getSelection()?.isCollapsed) {
      foldPointerDown = null
      return
    }
  }
  foldPointerDown = null
  toggle(nodeId)
}

async function copyFoldedNode(line: JsonLine): Promise<void> {
  if (!line.nodeId) return
  try {
    unwrapClipboard(await clipboard.write(formatJsonValue(line.value)))
    copiedNodeId.value = line.nodeId
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      if (copiedNodeId.value === line.nodeId) copiedNodeId.value = null
    }, 1500)
  } catch {
    emit('copyError', '复制失败，请检查剪贴板权限。')
  }
}

function slicePart(range: Range, lineEl: HTMLElement, part: string): string | undefined {
  const el = lineEl.querySelector<HTMLElement>(`[data-copy-part="${part}"]`)
  if (!el || !range.intersectsNode(el)) return undefined
  const sub = document.createRange()
  sub.selectNodeContents(el)
  if (range.compareBoundaryPoints(Range.START_TO_START, sub) > 0) {
    sub.setStart(range.startContainer, range.startOffset)
  }
  if (range.compareBoundaryPoints(Range.END_TO_END, sub) < 0) {
    sub.setEnd(range.endContainer, range.endOffset)
  }
  return sub.toString() || undefined
}

function handleCopy(event: ClipboardEvent): void {
  const root = editorRoot.value
  const selection = window.getSelection()
  if (!root || !selection || !selection.rangeCount || selection.isCollapsed) return
  const range = selection.getRangeAt(0)
  if (!root.contains(range.commonAncestorContainer) && !range.intersectsNode(root)) return

  const active = document.activeElement
  if (active instanceof HTMLElement && active.isContentEditable && root.contains(active) && active.contains(range.commonAncestorContainer)) {
    return
  }

  const currentLines = lines.value
  const slices: SelectedLineSlice[] = []
  root.querySelectorAll<HTMLElement>('.json-code-line[data-line-index]').forEach(lineEl => {
    if (!range.intersectsNode(lineEl)) return
    const index = Number(lineEl.dataset.lineIndex)
    const line = currentLines[index]
    if (!line) return
    slices.push({
      line,
      key: slicePart(range, lineEl, 'key'),
      colon: slicePart(range, lineEl, 'colon'),
      open: slicePart(range, lineEl, 'open'),
      summary: slicePart(range, lineEl, 'summary'),
      close: slicePart(range, lineEl, 'close'),
      value: slicePart(range, lineEl, 'value'),
      comma: slicePart(range, lineEl, 'comma'),
    })
  })

  const text = serializeSelectedJsonLines(slices)
  if (!text) return
  event.preventDefault()
  if (event.clipboardData) {
    event.clipboardData.setData('text/plain', text)
  } else {
    void clipboard.write(text)
  }
}

function activateEdit(event: MouseEvent, id: string): void {
  if (event.button !== 0 || editingToken.value === id) return
  const el = event.currentTarget as HTMLElement
  const selection = window.getSelection()
  let start = 0
  let end = 0
  if (selection && selection.rangeCount > 0) {
    const range = selection.getRangeAt(0)
    if (!el.contains(range.startContainer) || !el.contains(range.endContainer)) return
    const pre = document.createRange()
    pre.selectNodeContents(el)
    pre.setEnd(range.startContainer, range.startOffset)
    start = pre.toString().length
    pre.setEnd(range.endContainer, range.endOffset)
    end = pre.toString().length
  }
  editingToken.value = id
  void nextTick(() => {
    if (!el.isConnected || editingToken.value !== id) return
    el.focus({ preventScroll: true })
    const textNode = el.firstChild
    if (textNode && textNode.nodeType === Node.TEXT_NODE) {
      const max = textNode.textContent?.length ?? 0
      const nextRange = document.createRange()
      nextRange.setStart(textNode, Math.min(start, max))
      nextRange.setEnd(textNode, Math.min(end, max))
      const activeSelection = window.getSelection()
      activeSelection?.removeAllRanges()
      activeSelection?.addRange(nextRange)
    }
  })
}

function valueType(value: unknown): string {
  if (value instanceof JsonNumber) return 'number'
  if (value === null) return 'null'
  return typeof value
}

function onValueBlur(line: JsonLine, id: string, event: Event): void {
  const raw = (event.currentTarget as HTMLElement).textContent ?? ''
  if (editingToken.value === id) editingToken.value = null
  if (raw !== primitiveJsonText(line.value)) emit('edit', line.path ?? [], raw)
}

function finishEdit(event: KeyboardEvent, line: JsonLine): void {
  if (event.key === 'Enter') {
    event.preventDefault()
    const target = event.currentTarget as HTMLElement
    if (line.label !== undefined && !line.arrayItem) {
      pending.value = { afterPath: line.path ?? [], parentPath: (line.path ?? []).slice(0, -1), depth: line.depth }
      void nextTick(() => document.querySelector<HTMLElement>('[aria-label="新字段名"]')?.focus())
    }
    target.blur()
  }
}

function finishKey(event: KeyboardEvent): void {
  if (event.key === 'Enter') { event.preventDefault(); (event.currentTarget as HTMLElement).blur() }
}

function onKeyBlur(line: JsonLine, id: string, event: Event): void {
  const raw = (event.currentTarget as HTMLElement).textContent ?? ''
  if (editingToken.value === id) editingToken.value = null
  if (raw !== JSON.stringify(line.label)) emit('rename', line.path ?? [], raw)
}

function samePath(left: string[], right: string[]): boolean { return left.length === right.length && left.every((part, index) => part === right[index]) }
function pendingEnter(event: KeyboardEvent, target: 'key' | 'value'): void {
  if (event.key !== 'Enter') return
  event.preventDefault()
  const row = (event.currentTarget as HTMLElement).closest('.json-pending-line')
  if (target === 'key') row?.querySelector<HTMLElement>('[aria-label="新字段值"]')?.focus()
  else {
    const key = row?.querySelector<HTMLElement>('[aria-label="新字段名"]')?.textContent ?? ''
    const value = row?.querySelector<HTMLElement>('[aria-label="新字段值"]')?.textContent ?? ''
    emit('add', pending.value?.parentPath ?? [], key, value); pending.value = null
  }
}
function pendingBlur(): void {
  const key = document.querySelector<HTMLElement>('[aria-label="新字段名"]')?.textContent
  const value = document.querySelector<HTMLElement>('[aria-label="新字段值"]')?.textContent
  if (!key && !value) pending.value = null
}

function previewImage(event: MouseEvent, line: JsonLine): void {
  if (imageValue(line.value, line.fieldKey)) emit('preview', event, line.value, line.fieldKey || '图片')
}

function imageValue(value: unknown, key: string): boolean {
  if (typeof value !== 'string' || !/^https?:\/\//i.test(value.trim())) return false
  return /image|picture|图片|封面|头像|url/i.test(key) || /\.(?:png|jpe?g|gif|webp|svg|bmp)(?:[?#].*)?$/i.test(value.trim())
}

onUnmounted(() => clearTimeout(copiedTimer))
</script>

<template>
  <div ref="editorRoot" class="json-code-editor" :class="{ 'json-wrap': wrap }" role="document" aria-label="JSON 内容" @copy="handleCopy">
    <template v-for="(line, index) in lines" :key="`${line.number}-${line.nodeId ?? line.kind}`">
    <div class="json-code-line" :data-line-index="index">
      <button
        class="json-line-gutter"
        :class="{ 'is-foldable': !!line.nodeId }"
        :aria-label="line.nodeId ? (line.collapsed ? '展开 JSON 节点' : '折叠 JSON 节点') : `第 ${line.number} 行`"
        :aria-expanded="line.nodeId ? !line.collapsed : undefined"
        :title="line.nodeId ? (line.collapsed ? '展开' : '折叠') : undefined"
        @click="line.nodeId && toggle(line.nodeId)"
      >
        <ChevronRight v-if="line.nodeId && line.collapsed" class="json-fold-icon" :size="14" />
        <ChevronDown v-else-if="line.nodeId" class="json-fold-icon" :size="14" />
        <span v-else class="json-fold-icon-space" />
        <span class="json-line-number">{{ line.number }}</span>
      </button>

      <div class="json-code-content" :style="{ paddingLeft: `${line.depth * 18}px` }">
        <span v-if="line.label !== undefined" class="json-syntax-key">
          <span v-if="props.editable" class="json-search-token">
            <span class="json-editable-key" data-copy-part="key" :data-search-token="tokenId(line, 'key')" :contenteditable="editingToken === tokenId(line, 'key') ? 'true' : undefined" spellcheck="false" role="textbox" :aria-label="`编辑字段名 ${line.label}`" @mouseup="activateEdit($event, tokenId(line, 'key'))" @blur="onKeyBlur(line, tokenId(line, 'key'), $event)" @keydown="finishKey($event)">{{ JSON.stringify(line.label) }}</span>
            <JsonSearchHighlights v-if="searchMatches?.has(tokenId(line, 'key'))" :text="JSON.stringify(line.label)" :matches="searchMatches.get(tokenId(line, 'key'))!" :current="currentMatch ?? -1" />
          </span>
          <span v-else data-copy-part="key">{{ JSON.stringify(line.label) }}</span><span class="json-syntax-colon" data-copy-part="colon">:</span>
        </span>
        <template v-if="line.kind === 'container'">
          <span class="json-syntax-punctuation" data-copy-part="open">{{ line.opening }}</span>
          <template v-if="line.collapsed">
            <button type="button" class="json-syntax-folded" data-copy-part="summary" title="展开 JSON 节点" @mousedown="onFoldMouseDown" @click="onFoldPillClick($event, line.nodeId)">… {{ line.itemCount }} 项</button>
            <span class="json-syntax-punctuation" data-copy-part="close">{{ line.closing }}</span>
          </template>
          <span v-if="line.collapsed && (line.comma || pending && samePath(pending.afterPath, line.path ?? []))" class="json-syntax-punctuation" data-copy-part="comma">,</span>
          <button
            v-if="line.collapsed && line.nodeId"
            type="button"
            class="json-folded-copy"
            :class="{ 'is-copied': copiedNodeId === line.nodeId }"
            :title="copiedNodeId === line.nodeId ? '已复制' : (line.label !== undefined ? `复制 ${line.label} 的 JSON` : '复制折叠的 JSON')"
            :aria-label="line.label !== undefined ? `复制 ${line.label} 的 JSON` : '复制折叠的 JSON'"
            @click.stop="copyFoldedNode(line)"
          >
            <Check v-if="copiedNodeId === line.nodeId" :size="11" />
            <Copy v-else :size="11" />
            <span>{{ copiedNodeId === line.nodeId ? '已复制' : '复制' }}</span>
          </button>
        </template>

        <template v-else-if="line.kind === 'close'">
          <span class="json-syntax-punctuation" data-copy-part="close">{{ line.closing }}</span><span v-if="line.comma" class="json-syntax-punctuation" data-copy-part="comma">,</span>
        </template>

        <template v-else>
          <span v-if="props.editable" class="json-search-token value-token">
            <span class="json-editable-value" data-copy-part="value" :class="[`json-type-${valueType(line.value)}`, { 'json-editable-image': imageValue(line.value, line.fieldKey) }]" :data-search-token="tokenId(line, 'value')" :contenteditable="editingToken === tokenId(line, 'value') ? 'true' : undefined" spellcheck="false" role="textbox" :aria-label="`编辑 ${line.fieldKey || '值'}`" @mouseup="activateEdit($event, tokenId(line, 'value'))" @blur="onValueBlur(line, tokenId(line, 'value'), $event)" @keydown="finishEdit($event, line)" @mouseenter="previewImage($event, line)" @mouseleave="emit('leave')">{{ primitiveJsonText(line.value) }}</span>
            <JsonSearchHighlights v-if="searchMatches?.has(tokenId(line, 'value'))" :text="primitiveJsonText(line.value)" :matches="searchMatches.get(tokenId(line, 'value'))!" :current="currentMatch ?? -1" />
          </span>
          <span
            v-else-if="imageValue(line.value, line.fieldKey)"
            class="json-syntax-value json-syntax-image"
            data-copy-part="value"
            @mouseenter="emit('preview', $event, line.value, line.fieldKey || '图片')"
            @mouseleave="emit('leave')"
          >{{ primitiveJsonText(line.value) }}</span>
          <span v-else class="json-syntax-value" data-copy-part="value" :class="`json-type-${valueType(line.value)}`">{{ primitiveJsonText(line.value) }}</span><span v-if="line.comma || pending && samePath(pending.afterPath, line.path ?? [])" class="json-syntax-punctuation" data-copy-part="comma">,</span>
        </template>
      </div>
    </div>
    <div v-if="pending && samePath(pending.afterPath, line.path ?? [])" class="json-code-line json-pending-line">
      <span class="json-line-gutter json-pending-gutter" aria-hidden="true"><span class="json-fold-icon-space" /><span class="json-line-number" /></span>
      <div class="json-code-content" :style="{ paddingLeft: `${pending.depth * 18}px` }"><span class="json-editable-key json-pending-key" contenteditable="true" spellcheck="false" role="textbox" aria-label="新字段名" @keydown="pendingEnter($event, 'key')" @blur="pendingBlur"></span><span class="json-syntax-colon">: </span><span class="json-editable-value json-pending-value" contenteditable="true" spellcheck="false" role="textbox" aria-label="新字段值" @keydown="pendingEnter($event, 'value')" @blur="pendingBlur"></span></div>
    </div>
    </template>
  </div>
</template>

<style scoped>
.json-code-editor {
  --key: #0f766e;
  --string: #b45309;
  --number: #4f46e5;
  --boolean: #be123c;
  min-width: max-content;
  background: var(--bg-surface);
  font: 13px/24px var(--font-mono);
}
[data-theme="dark"] .json-code-editor {
  --key: #5eead4;
  --string: #fcd34d;
  --number: #a5b4fc;
  --boolean: #fda4af;
}
.json-code-line { display: flex; min-height: 25px; white-space: pre; }
.json-code-line:hover { background: var(--bg-subtle); }
.json-line-gutter {
  position: sticky;
  left: 0;
  z-index: 1;
  display: grid;
  grid-template-columns: 1fr 14px;
  align-content: start;
  align-items: center;
  flex: 0 0 66px;
  height: auto;
  padding: 0 6px 0 2px;
  color: var(--text-muted);
  background: var(--bg-subtle);
  border-right: 1px solid var(--border-subtle);
  text-align: right;
  user-select: none;
  cursor: default;
}
.json-line-gutter.is-foldable { cursor: pointer; }
.json-line-gutter.is-foldable:is(:hover, :focus-visible, [aria-expanded="false"]) {
  background: var(--bg-subtle);
  box-shadow: inset 0 0 0 40px var(--accent-soft);
  color: var(--accent-hover);
  font-weight: 600;
  border-radius: 5px;
}
.json-line-number { grid-area: 1 / 1; padding-right: 4px; font-size: 12px; font-variant-numeric: tabular-nums; }
.json-fold-icon, .json-fold-icon-space { grid-area: 1 / 2; }
.json-code-content { min-width: max-content; margin-left: 12px; padding-right: 14px; }
.json-code-editor.json-wrap { min-width: 0; width: 100%; }
.json-wrap .json-code-content { flex: 1; min-width: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
.json-syntax-key, .json-editable-key { color: var(--key); font-weight: 550; }
.json-syntax-colon, .json-syntax-punctuation { color: var(--text-muted); }
.json-syntax-colon { margin-right: .55ch; }
.json-editable-value, .json-editable-key { display: inline-block; min-width: 1ch; outline: none; border-bottom: 1px solid transparent; cursor: text; }
.json-editable-value { padding-inline: 1px; }
.json-editable-value:focus, .json-editable-key:focus { border-color: var(--accent); background: var(--accent-soft); }
.json-search-token { position: relative; isolation: isolate; display: inline-block; }
.json-search-token > .json-search-highlights { position: absolute; z-index: -1; inset: 0; white-space: pre; }
.value-token > .json-search-highlights { padding-inline: 1px; }
.json-type-string, .json-syntax-image { color: var(--string); }
.json-type-number { color: var(--number); }
.json-type-boolean, .json-type-null { color: var(--boolean); }
.json-type-undefined { color: var(--text-muted); }
.json-editable-image, .json-syntax-image { cursor: zoom-in; text-decoration: underline; text-underline-offset: 2px; }
.json-editable-image:focus { cursor: text; }
.json-syntax-folded {
  margin: 0 4px;
  padding: 0 7px;
  height: 19px;
  border-radius: 5px;
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  color: var(--accent-hover);
  font: 600 11px/17px var(--font-mono);
  user-select: text;
}
.json-syntax-folded:hover { background: var(--accent-soft-hover); }
.json-folded-copy {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  margin-left: 8px;
  padding: 0 6px;
  height: 19px;
  border-radius: 5px;
  border: 1px solid var(--border-strong);
  background: var(--bg-subtle);
  color: var(--text-muted);
  font: 500 11px/17px var(--font-sans);
  vertical-align: middle;
  opacity: 0.72;
  transition: opacity 140ms var(--ease), color 140ms var(--ease), background-color 140ms var(--ease), border-color 140ms var(--ease);
}
.json-code-line:hover .json-folded-copy,
.json-folded-copy:focus-visible {
  opacity: 1;
}
.json-folded-copy:hover {
  opacity: 1;
  color: var(--accent-hover);
  background: var(--accent-soft);
  border-color: var(--accent-border);
}
.json-folded-copy.is-copied {
  opacity: 1;
  color: var(--emerald);
  background: var(--emerald-soft);
  border-color: rgba(5, 150, 105, 0.28);
}
</style>
