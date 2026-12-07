<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { Image as ImageIcon, LoaderCircle, Maximize, Minus, Plus } from '@lucide/vue'
import { parseHttpUrl } from '../../src/shared/http-url'

const props = defineProps<{ input?: string | null }>()
const address = ref(props.input ?? '')
const viewport = ref<HTMLElement>()
const viewportSize = ref({ width: 0, height: 0 })
const imageSize = ref<{ width: number; height: number }>()
const request = ref<{ id: number; url: string }>()
const error = ref('')
const manualZoom = ref<number>()
const MIN_ZOOM = 10, MAX_ZOOM = 400, ZOOM_STEP = 10, PADDING = 16
let sequence = 0
let observer: ResizeObserver | undefined

const fitZoom = computed(() => {
  if (!imageSize.value) return 100
  const width = Math.max(1, viewportSize.value.width - 2 * PADDING)
  const height = Math.max(1, viewportSize.value.height - 2 * PADDING)
  return 100 * Math.min(1, width / imageSize.value.width, height / imageSize.value.height)
})
const zoom = computed(() => manualZoom.value ?? fitZoom.value)
const roundedZoom = computed(() => Math.round(zoom.value))
const zoomLabel = computed(() => roundedZoom.value ? `${roundedZoom.value}%` : '<1%')
const displayedSize = computed(() => imageSize.value ? {
  width: `${imageSize.value.width * zoom.value / 100}px`,
  height: `${imageSize.value.height * zoom.value / 100}px`,
} : undefined)

function resetScroll() {
  viewport.value?.scrollTo(0, 0)
}
function fit() {
  manualZoom.value = undefined
  resetScroll()
}
function setZoom(value: number) {
  manualZoom.value = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, value))
}
function zoomWheel(event: WheelEvent) {
  if (!imageSize.value || (!event.ctrlKey && !event.metaKey) || event.deltaY === 0) return
  event.preventDefault()
  const zoomingIn = event.deltaY < 0
  if (zoomingIn ? zoom.value >= MAX_ZOOM : zoom.value <= MIN_ZOOM) return
  setZoom(zoom.value + (zoomingIn ? ZOOM_STEP : -ZOOM_STEP))
}
function toggleFit() {
  if (manualZoom.value === undefined) setZoom(fitZoom.value === 100 ? 200 : 100)
  else fit()
}
function submit() {
  const url = address.value.trim()
  address.value = url
  imageSize.value = undefined
  fit()
  error.value = parseHttpUrl(url) ? '' : '请输入有效的 HTTP 或 HTTPS 网址。'
  request.value = error.value ? undefined : { id: ++sequence, url }
}
function currentImage(event: Event) {
  const image = event.currentTarget as HTMLImageElement
  if (Number(image.dataset.request) === request.value?.id) return image
}
function failed(event: Event) {
  if (currentImage(event)) error.value = '图片加载失败，请检查地址后重试。'
}
function loaded(event: Event) {
  const image = currentImage(event)
  if (!image) return
  if (!image.naturalWidth || !image.naturalHeight) {
    failed(event)
    return
  }
  imageSize.value = { width: image.naturalWidth, height: image.naturalHeight }
}
onMounted(() => {
  const element = viewport.value!
  const measure = () => { viewportSize.value = { width: element.clientWidth, height: element.clientHeight } }
  measure()
  observer = new ResizeObserver(measure)
  observer.observe(element)
})
onUnmounted(() => observer?.disconnect())
if (address.value) submit()
</script>

<template>
  <main class="preview-page">
    <form class="address-bar" @submit.prevent="submit">
      <input v-model="address" class="address" aria-label="图片网址" placeholder="粘贴或输入图片网址" type="text" inputmode="url" autocomplete="off" spellcheck="false" />
      <button class="button primary" type="submit">预览</button>
    </form>

    <section ref="viewport" class="viewport" aria-label="图片预览区" tabindex="0" :aria-busy="!!request && !imageSize && !error" @wheel="zoomWheel">
      <div class="image-stage">
        <img v-if="request" v-show="imageSize && !error" :key="request.id" :data-request="request.id" :src="request.url" :style="displayedSize" :class="{ zoomed: manualZoom !== undefined }" alt="预览图片" referrerpolicy="no-referrer" draggable="false" @load="loaded" @error="failed" @dblclick="toggleFit" />
        <p v-if="error" class="preview-message failure" role="alert">{{ error }}</p>
        <p v-else-if="!imageSize" class="preview-message" role="status">
          <LoaderCircle v-if="request" class="spin" :size="28" aria-hidden="true" />
          <ImageIcon v-else :size="32" aria-hidden="true" />
          {{ request ? '正在加载图片…' : '输入网址后预览图片' }}
        </p>
      </div>
    </section>

    <div class="zoom-bar" role="group" aria-label="缩放控制">
      <button class="icon-button" type="button" title="缩小" aria-label="缩小" :disabled="!imageSize || zoom <= MIN_ZOOM" @click="setZoom(roundedZoom - ZOOM_STEP)"><Minus :size="17" /></button>
      <input class="zoom-slider" type="range" aria-label="缩放百分比" :aria-valuetext="zoomLabel" :min="MIN_ZOOM" :max="MAX_ZOOM" :value="roundedZoom" :disabled="!imageSize" @input="setZoom(($event.target as HTMLInputElement).valueAsNumber)" />
      <button class="icon-button" type="button" title="放大" aria-label="放大" :disabled="!imageSize || zoom >= MAX_ZOOM" @click="setZoom(roundedZoom + ZOOM_STEP)"><Plus :size="17" /></button>
      <output class="zoom-value" aria-label="当前缩放">{{ imageSize ? zoomLabel : '—' }}</output>
      <button class="button secondary fit-button" type="button" :disabled="!imageSize" :aria-pressed="!!imageSize && manualZoom === undefined" @click="fit"><Maximize :size="15" />适合窗口</button>
      <span class="zoom-hint">Ctrl/⌘ + 滚轮</span>
    </div>
  </main>
</template>

<style scoped>
.preview-page {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  height: 100vh;
  color-scheme: dark;
  color: #edf2f5;
  background: var(--canvas);
  --accent: #69b8a2;
  --accent-hover: #82c8b3;
  --canvas: #0d1014;
  --line: #353e48;
  --surface: #1a2027;
  --text-secondary: #aab5c1;
}
.address-bar, .zoom-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 14px;
  background: var(--surface);
}
.address-bar { border-bottom: 1px solid var(--line); }
.address {
  flex: 1;
  min-width: 0;
  height: 38px;
  padding: 0 10px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: #20262e;
  color: #edf2f5;
}
.address::placeholder { color: #85919e; }
.address-bar .primary { color: #112922; }
.viewport {
  overflow: auto;
}
.viewport:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
.image-stage {
  display: grid;
  place-items: center;
  width: max-content;
  height: max-content;
  min-width: 100%;
  min-height: 100%;
  padding: 16px;
}
.image-stage img {
  display: block;
  cursor: zoom-in;
  user-select: none;
}
.image-stage img.zoomed { cursor: zoom-out; }
.preview-message {
  display: grid;
  justify-items: center;
  gap: 10px;
  color: var(--text-secondary);
  text-align: center;
}
.failure { color: #f09a91; }
.zoom-bar {
  justify-content: center;
  border-top: 1px solid var(--line);
}
.zoom-bar .icon-button:not(:disabled) { color: #bac5cf; }
.zoom-bar .icon-button:hover:not(:disabled) { background: #27313a; color: #fff; }
.zoom-slider {
  width: clamp(64px, 23vw, 220px);
  min-width: 0;
  accent-color: var(--accent);
}
.zoom-value {
  width: 48px;
  text-align: center;
  font-variant-numeric: tabular-nums;
  color: #edf2f5;
}
.fit-button {
  min-height: 32px;
  padding: 5px 9px;
  background: #20262e;
  border-color: #414c58;
  color: #d9e1e8;
}
.fit-button:hover:not(:disabled) { background: #2a333d; border-color: #62717e; }
.fit-button:disabled { color: #84909d; }
.fit-button[aria-pressed="true"] { color: var(--accent); border-color: #69b8a2; }
.zoom-hint { color: #84909d; font-size: 12px; white-space: nowrap; }
@media (max-width: 620px) {
  .zoom-hint { display: none; }
}
</style>
