<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import { ChevronDown, ChevronRight } from '@lucide/vue'
import { JsonNumber } from '../json-document'
import type { SearchMatch, SearchTarget } from '../json-search'
import JsonSearchHighlights from './JsonSearchHighlights.vue'

type JsonLine = {
  number: number
  depth: number
  kind: 'container' | 'primitive' | 'close'
  nodeId?: string
  label?: string
  value?: unknown
  fieldKey: string
  opening?: '{' | '['
  closing?: '}' | ']'
  collapsed?: boolean
  itemCount?: number
  comma?: boolean
  arrayItem?: boolean
  path?: string[]
}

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
}>()

const collapsedPaths = ref(new Set<string>())
const pending = ref<{ afterPath: string[]; parentPath: string[]; depth: number } | null>(null)
const isContainer = (value: unknown): value is Record<string, unknown> | unknown[] => value !== null && typeof value === 'object' && !(value instanceof JsonNumber)
const entriesOf = (value: Record<string, unknown> | unknown[]): [string, unknown][] => Array.isArray(value)
  ? value.map((item, index) => [String(index), item])
  : Object.entries(value)

function countExpandedLines(value: unknown): number {
  if (!isContainer(value)) return 1
  return 2 + entriesOf(value).reduce((total, [, child]) => total + countExpandedLines(child), 0)
}

function buildLines(value: unknown, folds?: ReadonlySet<string>): JsonLine[] {
  const output: JsonLine[] = []
  const counter = { value: 1 }

  function visit(
    current: unknown,
    depth: number,
    path: string[],
    label: string | undefined,
    parentIsArray: boolean,
    inheritedFieldKey: string,
    isLast: boolean,
  ): void {
    const fieldKey = label ?? inheritedFieldKey
    const comma = path.length > 0 && !isLast
    if (!isContainer(current)) {
      output.push({ number: counter.value, depth, kind: 'primitive', label, value: current, fieldKey, comma, arrayItem: parentIsArray, path })
      counter.value += 1
      return
    }

    const entries = entriesOf(current)
    const array = Array.isArray(current)
    const nodeId = JSON.stringify(path)
    const collapsed = folds?.has(nodeId)
    output.push({
      number: counter.value,
      depth,
      kind: 'container',
      nodeId,
      label,
      fieldKey,
      opening: array ? '[' : '{',
      closing: array ? ']' : '}',
      collapsed,
      itemCount: entries.length,
      comma,
      arrayItem: parentIsArray,
      value: current,
      path,
    })

    if (collapsed) {
      // 保持后续行号与完整 JSON 文本一致，即使中间节点已经折叠。
      counter.value += countExpandedLines(current)
      return
    }

    counter.value += 1
    entries.forEach(([key, child], index) => {
      visit(child, depth + 1, [...path, key], array ? undefined : key, array, label ?? inheritedFieldKey, index === entries.length - 1)
    })
    output.push({ number: counter.value, depth, kind: 'close', closing: array ? ']' : '}', fieldKey, comma })
    counter.value += 1
  }

  visit(value, 0, [], undefined, false, '', true)
  return output
}

const lines = computed(() => buildLines(props.value, collapsedPaths.value))

function tokenId(line: JsonLine, kind: 'key' | 'value'): string {
  return JSON.stringify([kind, ...(line.path ?? [])])
}

const searchTargets = computed(() => {
  const targets: SearchTarget[] = []
  for (const line of buildLines(props.value)) {
    if (line.label !== undefined) targets.push({ id: tokenId(line, 'key'), text: JSON.stringify(line.label), path: line.path })
    if (line.kind === 'primitive') targets.push({ id: tokenId(line, 'value'), text: primitive(line.value), path: line.path })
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

function primitive(value: unknown): string {
  if (value instanceof JsonNumber) return value.raw
  if (typeof value === 'string') return JSON.stringify(value)
  if (value === undefined) return 'undefined'
  return JSON.stringify(value)
}

function valueType(value: unknown): string {
  if (value instanceof JsonNumber) return 'number'
  if (value === null) return 'null'
  return typeof value
}

function editValue(line: JsonLine, event: Event): void {
  const raw = (event.currentTarget as HTMLElement).textContent ?? ''
  if (raw !== primitive(line.value)) emit('edit', line.path ?? [], raw)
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

function renameKey(line: JsonLine, event: Event): void {
  const raw = (event.currentTarget as HTMLElement).textContent ?? ''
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
</script>

<template>
  <div class="json-code-editor" :class="{ 'json-wrap': wrap }" role="document" aria-label="JSON 内容">
    <template v-for="line in lines" :key="`${line.number}-${line.nodeId ?? line.kind}`">
    <div class="json-code-line">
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
            <span class="json-editable-key" :data-search-token="tokenId(line, 'key')" contenteditable="true" spellcheck="false" role="textbox" :aria-label="`编辑字段名 ${line.label}`" @blur="renameKey(line, $event)" @keydown="finishKey($event)">{{ JSON.stringify(line.label) }}</span>
            <JsonSearchHighlights v-if="searchMatches?.has(tokenId(line, 'key'))" :text="JSON.stringify(line.label)" :matches="searchMatches.get(tokenId(line, 'key'))!" :current="currentMatch ?? -1" />
          </span>
          <template v-else>{{ JSON.stringify(line.label) }}</template><span class="json-syntax-colon">:</span>
        </span>
        <template v-if="line.kind === 'container'">
          <span class="json-syntax-punctuation">{{ line.opening }}</span>
          <template v-if="line.collapsed">
            <button type="button" class="json-syntax-folded" title="展开 JSON 节点" @click="line.nodeId && toggle(line.nodeId)">… {{ line.itemCount }} 项</button>
            <span class="json-syntax-punctuation">{{ line.closing }}</span>
          </template>
          <span v-if="line.collapsed && (line.comma || pending && samePath(pending.afterPath, line.path ?? []))" class="json-syntax-punctuation">,</span>
        </template>

        <template v-else-if="line.kind === 'close'">
          <span class="json-syntax-punctuation">{{ line.closing }}</span><span v-if="line.comma" class="json-syntax-punctuation">,</span>
        </template>

        <template v-else>
          <span v-if="props.editable" class="json-search-token value-token">
            <span class="json-editable-value" :class="[`json-type-${valueType(line.value)}`, { 'json-editable-image': imageValue(line.value, line.fieldKey) }]" :data-search-token="tokenId(line, 'value')" contenteditable="true" spellcheck="false" role="textbox" :aria-label="`编辑 ${line.fieldKey || '值'}`" @blur="editValue(line, $event)" @keydown="finishEdit($event, line)" @mouseenter="previewImage($event, line)" @mouseleave="emit('leave')">{{ primitive(line.value) }}</span>
            <JsonSearchHighlights v-if="searchMatches?.has(tokenId(line, 'value'))" :text="primitive(line.value)" :matches="searchMatches.get(tokenId(line, 'value'))!" :current="currentMatch ?? -1" />
          </span>
          <span
            v-else-if="imageValue(line.value, line.fieldKey)"
            class="json-syntax-value json-syntax-image"
            @mouseenter="emit('preview', $event, line.value, line.fieldKey || '图片')"
            @mouseleave="emit('leave')"
          >{{ primitive(line.value) }}</span>
          <span v-else class="json-syntax-value" :class="`json-type-${valueType(line.value)}`">{{ primitive(line.value) }}</span><span v-if="line.comma || pending && samePath(pending.afterPath, line.path ?? [])" class="json-syntax-punctuation">,</span>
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
.json-editable-value, .json-editable-key { display: inline-block; min-width: 1ch; outline: none; border-bottom: 1px solid transparent; }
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
.json-syntax-folded {
  margin: 0 4px;
  padding: 0 7px;
  height: 19px;
  border-radius: 5px;
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  color: var(--accent-hover);
  font: 600 11px/17px var(--font-mono);
}
.json-syntax-folded:hover { background: var(--accent-soft-hover); }
</style>
