<script setup lang="ts">
import { submitInSandbox } from '../sdk/submit'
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
      <ImageIcon :size="18" aria-hidden="true" />
      <input v-model="address" class="address" aria-label="图片网址" placeholder="粘贴或输入图片网址" type="text" inputmode="url" autocomplete="off" spellcheck="false" />
      <button class="button primary" type="submit" @click="submitInSandbox">预览</button>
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
  grid-template-rows: auto minmax(0, 1fr) 80px;
  height: 100%;
  background: #0b0e13;
  color: #f1f5f9;
  position: relative;
}
.address-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 14px;
  background: rgba(20, 25, 34, 0.9);
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
}
.viewport {
  overflow: auto;

  background: radial-gradient(circle at 50% 45%, #161d27 0%, #0b0e13 70%);
}
.zoom-bar {
  position: absolute;
  bottom: 18px;
  left: 50%;
  transform: translateX(-50%);
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7px 14px;
  border-radius: 999px;
  background: rgba(22, 27, 36, 0.88);
  -webkit-backdrop-filter: blur(18px);
  backdrop-filter: blur(18px);
  border: 1px solid rgba(255, 255, 255, 0.14);
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
}

.preview-page { color-scheme: dark; }
.address-bar svg { color: #94a3b8; }
.address { flex: 1; height: 34px; padding: 0 11px; font: 12.5px var(--font-mono); border: 1px solid #ffffff24; border-radius: 8px; background: #ffffff0f; }
.address::placeholder { color: #94a3b8; }
.address:focus { border-color: #2dd4bf; box-shadow: var(--ring); }
.viewport:focus-visible { outline-offset: -2px; }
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
  color: #cbd5e1;
  text-align: center;
}
.failure { color: #f09a91; }
.zoom-bar { width: max-content; max-width: calc(100% - 16px); }
.zoom-bar .icon-button { color: #cbd5e1; border-radius: 50%; }
.zoom-bar .icon-button:hover:not(:disabled), .zoom-bar .fit-button:hover:not(:disabled) { background: #ffffff1a; color: #fff; }
.zoom-slider { width: clamp(64px, 23vw, 220px); margin: 0; cursor: pointer; }
.zoom-value { min-width: 42px; text-align: center; font: 12px var(--font-mono); }
.fit-button { height: 30px; padding-inline: 9px; border-radius: 99px; border-color: #ffffff26; background: #ffffff0a; color: #e2e8f0; }
.fit-button[aria-pressed=true] { color: #5eead4; background: #14b8a61c; border-color: #14b8a666; }
.zoom-hint { color: #94a3b8; font-size: 12px; white-space: nowrap; }
@media (max-width: 620px) { .zoom-hint { display: none; } }
@media (max-width: 430px) { .zoom-bar { gap: 3px; padding-inline: 6px; } .fit-button { font-size: 12px; padding-inline: 6px; } }
</style>
