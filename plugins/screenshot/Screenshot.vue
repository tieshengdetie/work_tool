<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watchEffect } from 'vue'
import { ArrowUpRight, Check, Download, Move, Pin, Redo2, Square, SquareDashed, Type, Undo2, X } from '@lucide/vue'
import { request, subscribe, unwrap } from '../sdk'
import { compose, drawAnnotation, History, textFont, type Annotation, type Tool } from './annotations'
import { contains, insideRect, moveRect, pixelPoint, rectangle, resizeRect, windowAt, type Handle, type Point, type Rect, type Size } from './geometry'

const tools = [
  { id: 'rectangle', label: '矩形', icon: Square },
  { id: 'arrow', label: '箭头', icon: ArrowUpRight },
  { id: 'text', label: '文字', icon: Type },
  { id: 'cover', label: '实心遮挡', icon: SquareDashed },
] as const
const handles: Handle[] = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w']
const colors = ['#ff5252', '#ffcb50', '#4ff2a4', '#48afff', '#ffffff', '#171d20']
const directions: Record<string, Point> = {
  ArrowLeft: { x: -1, y: 0 }, ArrowRight: { x: 1, y: 0 },
  ArrowUp: { x: 0, y: -1 }, ArrowDown: { x: 0, y: 1 },
}
type Info = { session: string; mode: 'pinned' } |
  { session: string; mode: 'capture'; display: { pixelWidth: number; pixelHeight: number }; regions?: Rect[]; cursor?: [number, number] | null }
type Gesture =
  | { kind: 'select'; pointer: number; start: Point; client: Point; dragged: boolean; candidate?: Rect; original?: Rect }
  | { kind: 'move'; pointer: number; start: Point; original: Rect }
  | { kind: 'resize'; pointer: number; handle: Handle; original: Rect }
  | { kind: 'draw'; pointer: number; annotation: Exclude<Annotation, {kind: 'text'}> }

const info = ref<Info>(), url = ref(''), loaded = ref(false), busy = ref(false), error = ref('')
const root = ref<HTMLElement>(), image = ref<HTMLImageElement>(), canvas = ref<HTMLCanvasElement>()
const toolbar = ref<HTMLElement>(), editor = ref<HTMLTextAreaElement>()
const viewport = ref<Size>({ width: 1, height: 1 })
const toolbarSize = ref<Size>({ width: 0, height: 0 })
const selection = ref<Rect>(), gesture = ref<Gesture>(), tool = ref<Tool>()
const cursor = ref<Point>(), otherSelected = ref(false)
const text = ref<{ start: Point; value: string }>(), color = ref(colors[0]), width = ref(3), size = ref(24)
const history = reactive(new History())
const frame = computed<Size>(() => info.value?.mode === 'capture'
  ? { width: info.value.display.pixelWidth, height: info.value.display.pixelHeight } : { width: 1, height: 1 })
const visibleSelection = computed(() => selection.value && selection.value.width > 0 && selection.value.height > 0 ? selection.value : undefined)
const highlight = computed(() => {
  if (!loaded.value || selection.value || otherSelected.value) return
  const current = gesture.value
  if (current?.kind === 'select') return current.dragged ? undefined : current.candidate
  if (cursor.value && info.value?.mode === 'capture') return windowAt(info.value.regions ?? [], cursor.value, frame.value)
})
const visibleRegion = computed(() => visibleSelection.value ?? highlight.value)
const scale = computed(() => ({ x: viewport.value.width / frame.value.width, y: viewport.value.height / frame.value.height }))
let claimed = false
let claiming: Promise<void> | undefined
let observer: ResizeObserver | undefined
let alive = true
let pointerMoved = false
function setInitialCursor(position: [number, number] | null | undefined) {
  if (!pointerMoved) cursor.value = position ? { x: position[0], y: position[1] } : undefined
}
function focusEditor() { (editor.value ?? root.value)?.focus({ preventScroll: true }) }
function pngDataUrl(bytes: ArrayBuffer): string {
  const data = new Uint8Array(bytes)
  let binary = ''
  for (let offset = 0; offset < data.length; offset += 0x8000) {
    binary += String.fromCharCode(...data.subarray(offset, Math.min(offset + 0x8000, data.length)))
  }
  return `data:image/png;base64,${btoa(binary)}`
}
async function decodeFrame(bytes: ArrayBuffer): Promise<void> {
  const current = image.value
  try { await current?.decode() } catch { /* Some WebKit sandboxes reject blob:null without firing a useful error. */ }
  if (current && current.naturalWidth > 0 && current.naturalHeight > 0) return
  url.value = pngDataUrl(bytes)
  await nextTick()
  await image.value?.decode()
}
const stopCursor = subscribe<[number, number] | null>('screenshot:cursor', setInitialCursor)
const stopLock = subscribe<boolean>('screenshot:selection-lock', locked => { otherSelected.value = locked })
const stopFocus = subscribe('screenshot:focus', focusEditor)
const stopEscape = subscribe('screenshot:escape', () => { void escape() })

async function call<T>(operation: string, args = {}, bytes?: ArrayBuffer): Promise<T> {
  return unwrap(await request<T>(`native.screenshot.${operation}`, { session: info.value?.session, ...args }, bytes))
}

onMounted(async () => {
  try {
    info.value = await call<Info>('info')
    if (info.value.mode === 'capture') setInitialCursor(info.value.cursor)
    const bytes = await call<ArrayBuffer>('frame')
    if (!(bytes instanceof ArrayBuffer)) throw new Error('宿主返回的截图数据无效')
    if (!alive) return
    url.value = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
    await nextTick()
    await decodeFrame(bytes)
    if (!alive) return
    const current = image.value
    if (!current || (info.value.mode === 'capture' &&
      (current.naturalWidth !== frame.value.width || current.naturalHeight !== frame.value.height))) {
      throw new Error('截图图像尺寸无效')
    }
    loaded.value = true
    await nextTick()
    focusEditor()
    await call('ready')
  } catch (failure) {
    showError(failure)
    if (info.value) void call('failed').catch(() => {})
  }
})
onUnmounted(() => {
  alive = false
  stopCursor()
  stopLock()
  stopFocus()
  stopEscape()
  observer?.disconnect()
  if (url.value.startsWith('blob:')) URL.revokeObjectURL(url.value)
})
window.addEventListener('pagehide', () => { if (url.value.startsWith('blob:')) URL.revokeObjectURL(url.value) }, { once: true })

watchEffect(onCleanup => {
  if (!canvas.value) return
  const element = canvas.value
  const bounds = element.getBoundingClientRect()
  viewport.value = { width: bounds.width || 1, height: bounds.height || 1 }
  observer ??= new ResizeObserver(entries => {
    for (const { target, contentRect } of entries) {
      const size = { width: contentRect.width || 1, height: contentRect.height || 1 }
      if (target === canvas.value) viewport.value = size
      if (target === toolbar.value) toolbarSize.value = size
    }
  })
  observer.observe(element)
  const toolbarElement = toolbar.value
  if (toolbarElement) {
    observer.observe(toolbarElement)
    onCleanup(() => observer?.unobserve(toolbarElement))
  }
}, { flush: 'post' })

watchEffect(() => {
  const element = canvas.value
  if (!element) return
  const { width, height } = viewport.value
  const density = Math.min(window.devicePixelRatio || 1, 4096 / Math.max(width, height))
  const previewWidth = Math.max(1, Math.round(width * density))
  const previewHeight = Math.max(1, Math.round(height * density))
  if (element.width !== previewWidth) element.width = previewWidth
  if (element.height !== previewHeight) element.height = previewHeight
  const context = element.getContext('2d')
  if (!context) return
  context.setTransform(previewWidth / frame.value.width, 0, 0, previewHeight / frame.value.height, 0, 0)
  context.clearRect(0, 0, frame.value.width, frame.value.height)
  const rect = visibleSelection.value
  if (!rect) return
  context.save()
  context.beginPath()
  context.rect(rect.x, rect.y, rect.width, rect.height)
  context.clip()
  history.items.forEach(item => drawAnnotation(context, item))
  if (gesture.value?.kind === 'draw') drawAnnotation(context, gesture.value.annotation)
  context.restore()
}, { flush: 'post' })

function showError(failure: unknown) { error.value = failure instanceof Error ? failure.message : String(failure) }
function cssRect(rect: Rect) {
  return { left: `${rect.x * scale.value.x}px`, top: `${rect.y * scale.value.y}px`,
    width: `${rect.width * scale.value.x}px`, height: `${rect.height * scale.value.y}px` }
}
const selectionStyle = computed(() => visibleRegion.value ? cssRect(visibleRegion.value) : {})
const toolbarStyle = computed(() => {
  const rect = visibleSelection.value
  if (!rect) return {}
  const top = rect.y * scale.value.y, bottom = (rect.y + rect.height) * scale.value.y
  const right = (rect.x + rect.width) * scale.value.x
  const { width, height } = toolbarSize.value
  const x = Math.max(8, Math.min(right - width, viewport.value.width - width - 8))
  const y = bottom + height + 16 < viewport.value.height ? bottom + 9 : top > height + 16 ? top - height - 9 : Math.max(8, bottom - height - 9)
  return { left: `${x}px`, top: `${y}px` }
})
const textStyle = computed(() => {
  const value = text.value, rect = visibleSelection.value
  if (!value || !rect) return {}
  return {
    ...cssRect({ ...value.start, width: rect.x + rect.width - value.start.x, height: rect.y + rect.height - value.start.y }),
    fontFamily: textFont, fontSize: `${size.value * scale.value.y}px`, color: color.value,
  }
})
function point(event: PointerEvent | MouseEvent): Point {
  const bounds = canvas.value!.getBoundingClientRect()
  return pixelPoint({ x: event.clientX, y: event.clientY },
    { x: bounds.left, y: bounds.top, width: bounds.width, height: bounds.height }, frame.value)
}
function trackCursor(event: PointerEvent) {
  if (!canvas.value) return
  pointerMoved = true
  const bounds = canvas.value.getBoundingClientRect()
  if (event.clientX < bounds.left || event.clientX >= bounds.right ||
    event.clientY < bounds.top || event.clientY >= bounds.bottom) {
    cursor.value = undefined
    return
  }
  cursor.value = {
    x: (event.clientX - bounds.left) * frame.value.width / bounds.width,
    y: (event.clientY - bounds.top) * frame.value.height / bounds.height,
  }
}
function leave() {
  pointerMoved = true
  cursor.value = undefined
}
async function claim() {
  if (claimed) return
  claiming ??= call('claim').then(() => { claimed = true }).finally(() => { claiming = undefined })
  await claiming
}
async function release() {
  try {
    await claiming
    if (claimed) await call('release')
    claimed = false
  } catch (failure) { showError(failure) }
}
function pointerDown(event: PointerEvent) {
  if (event.button !== 0 || busy.value || gesture.value || !loaded.value || text.value || otherSelected.value) return
  if ((event.target as HTMLElement).closest('.capture-toolbar, .capture-message')) return
  const start = point(event), rect = selection.value
  const handle = (event.target as HTMLElement).dataset.handle as Handle | undefined
  error.value = ''
  root.value?.focus({ preventScroll: true })
  if (rect && handle) gesture.value = { kind: 'resize', pointer: event.pointerId, handle, original: rect }
  else if (rect && contains(rect, start)) {
    if (!tool.value) gesture.value = { kind: 'move', pointer: event.pointerId, start, original: rect }
    else if (tool.value === 'text') {
      if (start.x >= rect.x + rect.width || start.y >= rect.y + rect.height) return
      event.preventDefault()
      text.value = { start, value: '' }
      void nextTick(() => editor.value?.focus())
      return
    } else {
      gesture.value = { kind: 'draw', pointer: event.pointerId,
        annotation: { kind: tool.value, start, end: start, color: color.value, width: width.value } }
    }
  } else {
    if (tool.value) return
    trackCursor(event)
    gesture.value = {
      kind: 'select', pointer: event.pointerId, start, original: rect, candidate: highlight.value,
      client: { x: event.clientX, y: event.clientY }, dragged: false,
    }
    selection.value = undefined
    void claim().catch(failure => {
      if (gesture.value?.kind === 'select') cancelGesture()
      else if (!claimed) selection.value = undefined
      showError(failure)
    })
  }
  root.value?.setPointerCapture(event.pointerId)
}
function pointerMove(event: PointerEvent) {
  trackCursor(event)
  const current = gesture.value
  if (!current || current.pointer !== event.pointerId) return
  const end = point(event)
  if (current.kind === 'select') {
    current.dragged ||= Math.hypot(event.clientX - current.client.x, event.clientY - current.client.y) >= 4
    if (current.dragged || !current.candidate) selection.value = rectangle(current.start, end)
  }
  else if (current.kind === 'move') selection.value = moveRect(current.original, { x: end.x - current.start.x, y: end.y - current.start.y }, frame.value)
  else if (current.kind === 'resize') selection.value = resizeRect(current.original, current.handle, end, frame.value)
  else if (selection.value) current.annotation.end = insideRect(end, selection.value)
}
function pointerUp(event: PointerEvent) {
  const current = gesture.value
  if (!current || current.pointer !== event.pointerId) return
  pointerMove(event)
  gesture.value = undefined
  if (current.kind === 'select') {
    if (!current.dragged && current.candidate) selection.value = current.candidate
    if (visibleSelection.value) history.clear()
    else {
      selection.value = current.original
      if (!current.original) void release()
    }
  }
  if (current.kind === 'draw') {
    const { annotation } = current
    const moved = annotation.start.x !== annotation.end.x && annotation.start.y !== annotation.end.y
    if (moved || (annotation.kind === 'arrow' && (annotation.start.x !== annotation.end.x || annotation.start.y !== annotation.end.y))) history.add(annotation)
  }
}
function cancelGesture() {
  const current = gesture.value
  if (!current) return
  gesture.value = undefined
  if (current.kind !== 'draw') selection.value = current.original
  if (current.kind === 'select' && !current.original) void release()
  if (root.value?.hasPointerCapture(current.pointer)) root.value.releasePointerCapture(current.pointer)
}
function editText(commit: boolean) {
  const value = text.value
  if (!value) return
  if (commit && value.value.trim()) history.add({ kind: 'text', start: value.start, text: value.value, color: color.value, size: size.value })
  text.value = undefined
  root.value?.focus({ preventScroll: true })
}
async function escape() {
  if (busy.value) return
  if (text.value) editText(false)
  else if (gesture.value) cancelGesture()
  else if (tool.value) tool.value = undefined
  else if (selection.value) {
    selection.value = undefined
    history.clear()
    await release()
  } else {
    try { await call(info.value?.mode === 'pinned' ? 'close' : 'cancel') }
    catch (failure) { showError(failure) }
  }
}
function keyboard(event: KeyboardEvent) {
  if (event.isComposing) return
  if (event.key === 'Escape') {
    event.preventDefault()
    void escape()
    return
  }
  if (text.value) {
    if (event.key === 'Enter' && !event.shiftKey) { event.preventDefault(); editText(true) }
    return
  }
  const rect = visibleSelection.value
  if (!rect || busy.value || gesture.value) return
  if (event.key === 'Enter' && !(event.target as HTMLElement).closest('select')) {
    event.preventDefault()
    void submit('copy')
  } else if (directions[event.key] && !(event.target as HTMLElement).closest('select')) {
    event.preventDefault()
    selection.value = moveRect(rect, directions[event.key], frame.value)
  } else if ((event.ctrlKey || event.metaKey) && !event.altKey) {
    const key = event.key.toLowerCase()
    if (key === 'z' || key === 'y') {
      event.preventDefault()
      if (event.shiftKey || key === 'y') history.redo()
      else history.undo()
    }
  }
}
function doubleClick(event: MouseEvent) {
  if (!text.value && visibleSelection.value && !(event.target as HTMLElement).closest('.capture-toolbar') &&
    contains(visibleSelection.value, point(event))) void submit('copy')
}
async function submit(action: 'copy' | 'save' | 'pin') {
  const selection = visibleSelection.value
  if (!selection || !image.value || gesture.value || text.value || busy.value) return
  const rect = { ...selection }
  busy.value = true
  error.value = ''
  try {
    await claim()
    const bytes = await compose(image.value, rect, history.items)
    await call(action, { rect }, bytes)
  } catch (failure) { showError(failure) }
  finally { busy.value = false }
}
async function drag(event: PointerEvent) {
  if (event.button !== 0 || !loaded.value) return
  event.preventDefault()
  try { await call('drag') } catch (failure) { showError(failure) }
}
</script>

<template>
  <main v-if="info?.mode === 'pinned'" ref="root" class="pinned" tabindex="-1" @keydown="keyboard" @contextmenu.prevent>
    <img v-if="url" ref="image" :src="url" alt="置顶截图" draggable="false" @pointerdown="drag" />
    <button class="pin-close" type="button" aria-label="关闭置顶截图" title="关闭置顶截图" @click="escape"><X :size="17" /></button>
    <p v-if="error" role="alert" class="capture-message">{{ error }}</p>
  </main>
  <main v-else ref="root" class="capture" :class="{ 'has-tool': tool, 'is-busy': busy }" tabindex="-1"
    @keydown="keyboard" @contextmenu.prevent="escape" @pointerdown="pointerDown"
    @pointerenter="trackCursor" @pointermove="pointerMove" @pointerleave="leave"
    @pointerup="pointerUp" @lostpointercapture="cancelGesture" @pointercancel="cancelGesture" @dblclick="doubleClick">
    <img v-if="url" ref="image" :src="url" alt="" draggable="false" class="capture-frame" />
    <canvas ref="canvas" class="capture-annotations" aria-hidden="true" />
    <div v-if="!visibleRegion" class="capture-shade" />
    <div v-else class="capture-region" :class="visibleSelection ? 'capture-selection' : 'capture-preview'" :style="selectionStyle">
      <output class="capture-size" :class="{ below: visibleRegion.y * scale.y < 30 }"
        >{{ visibleRegion.width }} × {{ visibleRegion.height }} px</output>
      <template v-if="visibleSelection">
        <span v-for="handle in handles" :key="handle" class="capture-handle" :class="handle" :data-handle="handle" />
      </template>
    </div>
    <div v-if="loaded && highlight && !gesture && !error" class="capture-hint">单击选中 · 拖动框选 <kbd>Esc</kbd> 退出</div>
    <textarea v-if="text" ref="editor" v-model="text.value" class="capture-text" aria-label="截图文字"
      :style="textStyle" maxlength="500" @blur="editText(true)" @pointerdown.stop />
    <div v-if="visibleSelection && !gesture && !text" ref="toolbar" class="capture-toolbar"
      :style="toolbarStyle" role="group" aria-label="截图工具" @contextmenu.stop.prevent>
      <div class="capture-main">
        <div class="capture-tools" role="group" aria-label="标注工具">
          <button type="button" title="移动选区" aria-label="移动选区" :aria-pressed="!tool" :disabled="busy" @click="tool = undefined"><Move :size="17" /></button>
          <button v-for="item in tools" :key="item.id" type="button" :title="item.label" :aria-label="item.label"
            :aria-pressed="tool === item.id" :disabled="busy" @click="tool = tool === item.id ? undefined : item.id"><component :is="item.icon" :size="17" /></button>
          <span class="capture-separator" />
          <button type="button" title="撤销" aria-label="撤销" :disabled="busy || !history.items.length" @click="history.undo()"><Undo2 :size="17" /></button>
          <button type="button" title="重做" aria-label="重做" :disabled="busy || !history.redoItems.length" @click="history.redo()"><Redo2 :size="17" /></button>
        </div>
        <div class="capture-output">
          <button type="button" title="保存为 PNG" :disabled="busy" @click="submit('save')"><Download :size="16" />保存</button>
          <button type="button" title="置顶截图" :disabled="busy" @click="submit('pin')"><Pin :size="16" />置顶</button>
          <button class="capture-primary" type="button" title="复制到剪贴板（Enter）" :disabled="busy" @click="submit('copy')"><Check :size="16" />完成</button>
        </div>
      </div>
      <div v-if="tool && tool !== 'cover'" class="capture-options" role="group" aria-label="标注样式">
        <button v-for="swatch in colors" :key="swatch" type="button" class="capture-swatch"
          :style="{ '--swatch': swatch }" :title="swatch" :aria-label="'标注颜色 ' + swatch"
          :aria-pressed="color === swatch" :disabled="busy" @click="color = swatch" />
        <select v-if="tool === 'text'" v-model.number="size" aria-label="字号" :disabled="busy">
          <option v-for="item in [16, 24, 36, 48, 64]" :key="item" :value="item">{{ item }} px</option>
        </select>
        <select v-else v-model.number="width" aria-label="线宽" :disabled="busy">
          <option v-for="item in [2, 3, 6, 10]" :key="item" :value="item">{{ item }} px</option>
        </select>
      </div>
    </div>
    <p v-if="error" class="capture-message" role="alert">{{ error }}</p>
  </main>
</template>
