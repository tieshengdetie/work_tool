<script setup lang="ts">
import { computed, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from 'vue'
import { AlertCircle, ChevronLeft, ChevronRight, Clipboard, LoaderCircle, Play, Scan } from '@lucide/vue'
import { desktop, unwrap } from '../../sdk/desktop'
import { normalizeSingleQuestion } from '../single-question'
import type { CropRect, SingleQuestion } from '../single-question'

const props = defineProps<{ zoom: number; showInput: boolean }>()
const emit = defineEmits<{ zoom: [value: number] }>()
const text = ref(''), error = ref('')
const result = ref<SingleQuestion | null>(null)
const pageIndex = ref(0), loaded = ref(false), failed = ref(false)
const showAnswers = ref(true), showOcr = ref(true), showText = ref(true)
const stage = ref<HTMLElement>(), stageWidth = ref(800)
const page = computed(() => result.value?.pages[pageIndex.value])
const imageWidth = computed(() => Math.max(100, stageWidth.value - 64) * props.zoom)
let observer: ResizeObserver | undefined
function render(): void {
  error.value = ''
  try { result.value = normalizeSingleQuestion(JSON.parse(text.value)); pageIndex.value = 0; failed.value = false }
  catch (reason) { error.value = (reason as Error).message }
}
async function paste(): Promise<void> {
  try { text.value = unwrap(await desktop.readClipboard()); error.value = '' }
  catch (reason) { error.value = (reason as Error).message }
}
function clear(): void { text.value = ''; result.value = null; error.value = ''; pageIndex.value = 0 }
function position(rect: CropRect): Record<string, string> {
  const bounds = page.value!.bounds
  return { left: `${rect.x / bounds.width * 100}%`, top: `${rect.y / bounds.height * 100}%`, width: `${rect.width / bounds.width * 100}%`, height: `${rect.height / bounds.height * 100}%` }
}
watch(() => page.value?.url, () => { loaded.value = false; failed.value = false; stage.value?.scrollTo(0, 0) })
onMounted(() => {
  observer = new ResizeObserver(entries => { stageWidth.value = entries[0]?.contentRect.width || 800 })
  if (stage.value) observer.observe(stage.value)
})
onBeforeUnmount(() => observer?.disconnect())
onActivated(() => { if (stage.value) observer?.observe(stage.value) })
onDeactivated(() => observer?.disconnect())
</script>

<template>
  <section class="single-question-pane" aria-label="单题 OCR 与题框渲染">
    <div v-show="showInput" class="crop-input">
      <header><div><h3>单题 OCR 与题框</h3></div><button class="text-button" @click="paste"><Clipboard :size="14" />粘贴剪贴板</button></header>
      <label class="field"><textarea v-model="text" rows="4" aria-label="单题 OCR JSON" spellcheck="false" placeholder="粘贴包含 picture_url、question_boxes、answer_boxes 和 ocr_list 的 JSON" /></label>
      <div class="crop-actions"><button class="button primary" :disabled="!text.trim()" @click="render"><Play :size="14" />渲染单题</button><button class="button secondary" :disabled="!text && !result" @click="clear">清空单题</button><span v-if="result">题目 {{ result.questionId || '未提供编号' }} · {{ result.pages.length }} 页</span></div>
    </div>
    <p v-if="error" class="crop-message error" role="alert">{{ error }}</p>
    <p v-if="result?.skipped" class="crop-message error" role="status">{{ result.skipped }} 个框坐标无效或没有对应 page 的题框，已跳过。</p>
    <div v-if="page" class="crop-options"><label><input v-model="showAnswers" type="checkbox" /><i class="swatch answer" />答题框（蓝色实线）{{ page.answers.length }}</label><label><input v-model="showOcr" type="checkbox" /><i class="swatch ocr" />OCR 框（玫红虚线）{{ page.ocr.length }}</label><label><input v-model="showText" type="checkbox" />OCR 文本</label><span>第 {{ page.page }} 页 · {{ pageIndex + 1 }} / {{ result!.pages.length }}</span></div>
    <div class="crop-stage-shell">
      <div ref="stage" class="crop-stage">
        <div v-if="!page" class="crop-empty"><Scan :size="28" /><p>尚未载入单题 JSON</p></div>
        <div v-else-if="failed" class="crop-empty" role="alert"><AlertCircle :size="28" /><p>单题图片加载失败，请检查 picture_url 地址或网络。</p><button class="text-button" @click="failed = false">重试加载</button></div>
        <template v-else>
          <div v-if="!loaded" class="crop-empty"><LoaderCircle :size="24" class="spin" /><p>正在加载单题图片…</p></div>
          <div class="crop-sheet" :class="{ pending: !loaded }" :style="{ width: `${imageWidth}px` }">
            <img :key="page.url" :src="page.url" :alt="`单题第 ${page.page} 页学生作答裁图`" referrerpolicy="no-referrer" draggable="false" @load="loaded = true" @error="failed = true" @dblclick="emit('zoom', zoom > 0.5 ? 0.5 : 1)" />
            <div v-if="loaded" class="crop-overlay">
              <template v-if="showAnswers"><div v-for="(box, index) in page.answers" :key="`answer-${index}`" class="crop-box crop-answer" :style="position(box)" :aria-label="`答题框 ${index + 1}`" /></template>
              <template v-if="showOcr"><div v-for="(box, index) in page.ocr" :key="`ocr-${index}`" class="crop-box crop-ocr" :style="position(box)" :title="box.text" :aria-label="`OCR：${box.text}`"><span v-if="showText" class="crop-ocr-text">{{ box.text || '空文本' }}</span></div></template>
            </div>
          </div>
        </template>
      </div>
      <template v-if="result && result.pages.length > 1"><button class="crop-arrow previous" aria-label="单题上一页" :disabled="pageIndex === 0" @click="pageIndex--"><ChevronLeft :size="24" /></button><button class="crop-arrow next" aria-label="单题下一页" :disabled="pageIndex >= result.pages.length - 1" @click="pageIndex++"><ChevronRight :size="24" /></button></template>
    </div>
    <footer v-if="page">第 {{ page.page }} 页 · 题框原点 ({{ page.bounds.x }}, {{ page.bounds.y }}) · {{ page.bounds.width }} × {{ page.bounds.height }}</footer>
  </section>
</template>

<style scoped>
.single-question-pane { --answer-color: #006bd6; --ocr-color: #d60068; display: flex; flex-direction: column; min-height: 0; flex: 1; }
.crop-input { padding: 16px; border-bottom: 1px solid var(--border); background: var(--bg-subtle); }
.crop-input header { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 10px; }
.crop-input h3 { font-size: 14px; color: var(--text-primary); }
.crop-input textarea { font: 12px/1.7 var(--font-mono); min-height: 90px; max-height: 240px; }
.crop-actions, .crop-options { display: flex; align-items: center; flex-wrap: wrap; gap: 12px; }
.crop-actions { margin-top: 10px; }
.crop-actions span, .crop-options > span { font-size: 12px; color: var(--text-muted); }
.crop-options { padding: 12px 16px; border-bottom: 1px solid var(--border); }
.crop-options label { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-secondary); }
.swatch { width: 12px; height: 10px; border: 2px solid; }
.swatch.answer { border-color: var(--answer-color); }
.swatch.ocr { border-color: var(--ocr-color); border-style: dashed; }
.crop-message { padding: 8px 16px; white-space: pre-wrap; font-size: 12px; line-height: 1.7; }
.error { color: var(--rose); }
.crop-stage-shell { position: relative; min-height: 0; flex: 1; }
.crop-stage { height: 70vh; min-height: 360px; max-height: 1000px; overflow: auto; padding: 32px; background: var(--answer-canvas); scrollbar-width: thin; }
.crop-sheet { position: relative; margin: 0 auto; box-shadow: var(--shadow-md); }
.crop-sheet.pending { visibility: hidden; }
.crop-sheet img { display: block; width: 100%; height: auto; cursor: zoom-in; }
.crop-overlay { position: absolute; inset: 0; overflow: hidden; pointer-events: none; }
.crop-box { position: absolute; min-width: 1px; min-height: 1px; }
.crop-answer { outline: 3px solid var(--answer-color); outline-offset: 2px; box-shadow: 0 0 0 2px white; background: transparent; }
.crop-ocr { border: 3px dashed var(--ocr-color); background: transparent; pointer-events: auto; }
.crop-ocr-text { position: absolute; bottom: 100%; left: -2px; padding: 1px 4px; background: #b00055; color: white; font: 12px/1.5 var(--font-mono); max-width: 260px; overflow-wrap: anywhere; white-space: pre-wrap; }
.crop-empty { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; min-height: 280px; color: var(--text-muted); font-size: 13px; }
.crop-arrow { position: absolute; top: 50%; transform: translateY(-50%); display: grid; place-items: center; width: 36px; height: 52px; border: 1px solid var(--border-strong); border-radius: 9px; background: var(--bg-glass-strong); color: var(--text-secondary); }
.crop-arrow:disabled { opacity: 0.4; }
.previous { left: 10px; }
.next { right: 10px; }
footer { padding: 10px 16px; font: 12px/1.5 var(--font-mono); color: var(--text-muted); }
:global(.is-fullscreen .crop-input) { max-height: 35vh; overflow: auto; flex-shrink: 0; }
:global(.is-fullscreen .crop-stage) { height: 100%; min-height: 0; max-height: none; }

.crop-input header { flex-wrap: wrap; }
.crop-arrow:hover:not(:disabled) { color: var(--accent-hover); border-color: var(--accent-border); }
</style>
