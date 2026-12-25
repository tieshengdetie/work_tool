import { JsonNumber } from './json-document'

export type JsonLine = {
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

export type SelectedLineSlice = {
  line: JsonLine
  key?: string
  colon?: string
  open?: string
  summary?: string
  close?: string
  value?: string
  comma?: string
}

export const isJsonContainer = (value: unknown): value is Record<string, unknown> | unknown[] =>
  value !== null && typeof value === 'object' && !(value instanceof JsonNumber)

const entriesOf = (value: Record<string, unknown> | unknown[]): [string, unknown][] =>
  Array.isArray(value)
    ? value.map((item, index) => [String(index), item])
    : Object.entries(value)

function countExpandedLines(value: unknown): number {
  if (!isJsonContainer(value)) return 1
  return 2 + entriesOf(value).reduce((total, [, child]) => total + countExpandedLines(child), 0)
}

export function buildJsonLines(value: unknown, folds?: ReadonlySet<string>): JsonLine[] {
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
    if (!isJsonContainer(current)) {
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

export function primitiveJsonText(value: unknown): string {
  if (value instanceof JsonNumber) return value.raw
  if (typeof value === 'string') return JSON.stringify(value)
  if (value === undefined) return 'undefined'
  return JSON.stringify(value)
}

/** 将树节点按指定起始缩进层级格式化为多行 JSON，保留大整数原始字面量。 */
export function formatJsonValue(value: unknown, depth = 0): string {
  if (value instanceof JsonNumber) return value.raw
  if (value === null || typeof value === 'boolean') return String(value)
  if (typeof value === 'number') return JSON.stringify(value)
  if (typeof value === 'string') return JSON.stringify(value)
  if (Array.isArray(value)) {
    if (!value.length) return '[]'
    const childPad = '  '.repeat(depth + 1)
    const closePad = '  '.repeat(depth)
    return `[\n${value.map(item => `${childPad}${formatJsonValue(item, depth + 1)}`).join(',\n')}\n${closePad}]`
  }
  if (value && typeof value === 'object') {
    const entries = Object.entries(value)
    if (!entries.length) return '{}'
    const childPad = '  '.repeat(depth + 1)
    const closePad = '  '.repeat(depth)
    return `{\n${entries.map(([key, item]) => `${childPad}${JSON.stringify(key)}: ${formatJsonValue(item, depth + 1)}`).join(',\n')}\n${closePad}}`
  }
  return 'null'
}

function hasSelectedText(slice: SelectedLineSlice): boolean {
  return Boolean(slice.key || slice.colon || slice.open || slice.summary || slice.close || slice.value || slice.comma)
}

/** 根据选区覆盖到的行片段还原复制文本，自动展开被选中的折叠节点。 */
export function serializeSelectedJsonLines(slices: readonly SelectedLineSlice[]): string | null {
  const active = slices.filter(hasSelectedText)
  if (!active.length) return null

  const minDepth = Math.min(...active.map(item => item.line.depth))
  return active.map((slice, index) => {
    const { line } = slice
    const relDepth = line.depth - minDepth
    const foldedSelected = line.kind === 'container' && Boolean(line.collapsed) && (
      Boolean(slice.summary) || Boolean(slice.open && slice.close)
    )

    let out = ''
    if (slice.key) out += slice.key
    if (slice.colon) {
      const hasAfterColon = line.kind === 'container'
        ? (foldedSelected || Boolean(slice.open || slice.close))
        : Boolean(slice.value)
      out += hasAfterColon ? ': ' : slice.colon
    }

    if (line.kind === 'container' && line.collapsed) {
      out += foldedSelected
        ? formatJsonValue(line.value, relDepth)
        : `${slice.open ?? ''}${slice.close ?? ''}`
    } else if (line.kind === 'container') {
      out += slice.open ?? ''
    } else if (line.kind === 'close') {
      out += slice.close ?? ''
    } else {
      out += slice.value ?? ''
    }

    if (slice.comma) out += slice.comma

    const startedMidLine = index === 0 && line.label !== undefined && (
      !slice.key || !JSON.stringify(line.label).startsWith(slice.key)
    )
    return !startedMidLine && relDepth > 0 ? `${'  '.repeat(relDepth)}${out}` : out
  }).join('\n')
}
