<script setup lang="ts">
import { computed, ref } from 'vue'
import { ChevronDown, ChevronRight } from '@lucide/vue'
import { JsonNumber } from '../json-document'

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
}

const props = defineProps<{ value: unknown; wrap?: boolean }>()
const emit = defineEmits<{
  preview: [event: MouseEvent, value: unknown, key: string]
  leave: []
}>()

const collapsedPaths = ref(new Set<string>())
const isContainer = (value: unknown): value is Record<string, unknown> | unknown[] => value !== null && typeof value === 'object' && !(value instanceof JsonNumber)
const entriesOf = (value: Record<string, unknown> | unknown[]): [string, unknown][] => Array.isArray(value)
  ? value.map((item, index) => [String(index), item])
  : Object.entries(value)

function countExpandedLines(value: unknown): number {
  if (!isContainer(value)) return 1
  return 2 + entriesOf(value).reduce((total, [, child]) => total + countExpandedLines(child), 0)
}

function buildLines(value: unknown): JsonLine[] {
  const output: JsonLine[] = []
  const counter = { value: 1 }

  function visit(
    current: unknown,
    depth: number,
    path: string,
    label: string | undefined,
    parentIsArray: boolean,
    inheritedFieldKey: string,
    isLast: boolean,
  ): void {
    const fieldKey = label ?? inheritedFieldKey
    const comma = path !== 'root' && !isLast
    if (!isContainer(current)) {
      output.push({ number: counter.value, depth, kind: 'primitive', label, value: current, fieldKey, comma, arrayItem: parentIsArray })
      counter.value += 1
      return
    }

    const entries = entriesOf(current)
    const array = Array.isArray(current)
    const nodeId = path
    const collapsed = collapsedPaths.value.has(nodeId)
    const totalLines = countExpandedLines(current)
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
    })

    if (collapsed) {
      // 保持后续行号与完整 JSON 文本一致，即使中间节点已经折叠。
      counter.value += totalLines
      return
    }

    counter.value += 1
    entries.forEach(([key, child], index) => {
      visit(child, depth + 1, `${path}.${key}`, array ? undefined : key, array, label ?? inheritedFieldKey, index === entries.length - 1)
    })
    output.push({ number: counter.value, depth, kind: 'close', closing: array ? ']' : '}', fieldKey, comma })
    counter.value += 1
  }

  visit(value, 0, 'root', undefined, false, '', true)
  return output
}

const lines = computed(() => buildLines(props.value))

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

function keyText(line: JsonLine): string {
  if (line.label === undefined || line.arrayItem) return ''
  return `${JSON.stringify(line.label)}:`
}

function imageValue(value: unknown, key: string): boolean {
  if (typeof value !== 'string' || !/^https?:\/\//i.test(value.trim())) return false
  return /image|picture|图片|封面|头像|url/i.test(key) || /\.(?:png|jpe?g|gif|webp|svg|bmp)(?:[?#].*)?$/i.test(value.trim())
}
</script>

<template>
  <div class="json-code-editor" :class="{ 'json-wrap': wrap }" role="document" aria-label="JSON 内容">
    <div v-for="line in lines" :key="`${line.number}-${line.nodeId ?? line.kind}`" class="json-code-line">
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
        <template v-if="line.kind === 'container'">
          <span v-if="keyText(line)" class="json-syntax-key">{{ JSON.stringify(line.label) }}<span class="json-syntax-colon">:</span></span>
          <span class="json-syntax-punctuation">{{ line.opening }}</span>
          <template v-if="line.collapsed">
            <span class="json-syntax-folded"> … {{ line.itemCount }} 项 </span>
            <span class="json-syntax-punctuation">{{ line.closing }}</span>
          </template>
          <span v-if="line.collapsed && line.comma" class="json-syntax-punctuation">,</span>
        </template>

        <template v-else-if="line.kind === 'close'">
          <span class="json-syntax-punctuation">{{ line.closing }}</span><span v-if="line.comma" class="json-syntax-punctuation">,</span>
        </template>

        <template v-else>
          <span v-if="keyText(line)" class="json-syntax-key">{{ JSON.stringify(line.label) }}<span class="json-syntax-colon">:</span></span>
          <span
            v-if="imageValue(line.value, line.fieldKey)"
            class="json-syntax-value json-syntax-image"
            @mouseenter="emit('preview', $event, line.value, line.fieldKey || '图片')"
            @mouseleave="emit('leave')"
          >{{ primitive(line.value) }}</span>
          <span v-else class="json-syntax-value" :class="`json-type-${valueType(line.value)}`">{{ primitive(line.value) }}</span><span v-if="line.comma" class="json-syntax-punctuation">,</span>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.json-code-editor {
  min-width: max-content;
  color: #29323f;
  background: #fff;
  font: 13px/1.72 ui-monospace, SFMono-Regular, Consolas, "Liberation Mono", monospace;
}

.json-code-line {
  display: flex;
  min-height: 24px;
  white-space: pre;
}

.json-code-line:hover .json-code-content {
  background: #f5f8fc;
}

.json-line-gutter {
  position: sticky;
  left: 0;
  z-index: 1;
  display: grid;
  grid-template-columns: 46px 24px;
  align-items: center;
  width: 78px;
  min-width: 78px;
  height: 24px;
  padding: 0 4px 0 0;
  color: #8c98a8;
  background: #fafbfd;
  border: 0;
  border-right: 1px solid #e4e8ee;
  font: inherit;
  text-align: right;
  user-select: none;
}

.json-line-gutter.is-foldable {
  cursor: pointer;
}

.json-line-gutter.is-foldable:hover {
  color: #273b63;
  background: #e8eef7;
}

.json-fold-icon,
.json-fold-icon-space {
  grid-column: 2;
  grid-row: 1;
  width: 16px;
  height: 16px;
  color: #53677f;
}

.json-fold-icon-space {
  display: block;
}

.json-line-number {
  grid-column: 1;
  grid-row: 1;
  padding-right: 8px;
  color: #8a97a7;
  font-size: 12px;
  line-height: 24px;
}

.json-code-content {
  min-width: max-content;
  min-height: 24px;
  padding-right: 18px;
}

.json-code-editor.json-wrap { min-width: 0; width: 100%; }
.json-wrap .json-code-line { white-space: pre-wrap; align-items: stretch; }
.json-wrap .json-line-gutter { height: auto; min-height: 24px; align-content: start; }
.json-wrap .json-code-content { flex: 1; min-width: 0; white-space: pre-wrap; overflow-wrap: anywhere; }

.json-syntax-key {
  color: #a52d3d;
}

.json-syntax-colon,
.json-syntax-punctuation {
  color: #6f7887;
}

.json-syntax-value {
  color: #1768b2;
}

.json-type-string {
  color: #0068c9;
}

.json-type-number {
  color: #1264a5;
}

.json-type-boolean {
  color: #834eaa;
}

.json-type-null,
.json-type-undefined {
  color: #818b99;
}

.json-syntax-image {
  cursor: zoom-in;
  text-decoration: underline;
  text-decoration-color: #74a6d1;
  text-underline-offset: 2px;
}

.json-syntax-folded {
  color: #7f8998;
  font-style: italic;
}
</style>
