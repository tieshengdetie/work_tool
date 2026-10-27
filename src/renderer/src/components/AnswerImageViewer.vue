<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { AlertCircle, ChevronLeft, ChevronRight, Copy, LoaderCircle, Maximize2, Minus, Plus, Scan, Search } from '@lucide/vue'
import type { AnswerPage, QuestionBox, AnswerBox, AnswerImageKind } from '../student-images'
import { boxPercent, defaultImageKind, imageFor } from '../student-images'

const props = defineProps<{ page: AnswerPage; pageIndex: number; pageCount: number; boxes: QuestionBox[]; answerBoxes: AnswerBox[] }>()
const emit = defineEmits<{ copy: [id: string]; queryQuestion: [id: string]; changePage: [index: number] }>()
const kind = ref<AnswerImageKind>(defaultImageKind(props.page))
const zoom = ref(0.5)
const loaded = ref(false)
const failed = ref(false)
const fullscreen = ref(false)
const showBoxes = ref(true)
const showAnswerBoxes = ref(true)
const natural = ref({ width: 0, height: 0 })
const stage = ref<HTMLElement>()
const stageWidth = ref(800)
let observer: ResizeObserver | undefined
const modes: { id: AnswerImageKind; name: string }[] = [
  { id: 'merged', name: '批改结果图' }, { id: 'ocr', name: 'OCR 图片' },
  { id: 'questions', name: '题目框图' },
]
const source = computed(() => imageFor(props.page, kind.value))
const activeBoxes = computed(() => props.boxes.filter(box => box.page === props.page.index))
const activeAnswerBoxes = computed(() => props.answerBoxes.filter(box => box.page === props.page.index))
function overlapsQuestion(box: AnswerBox): boolean {
  return activeBoxes.value.some(question => question.x === box.x && question.y === box.y
    && question.width === box.width && question.height === box.height)
}
const dimensions = computed(() => ({ width: props.page.width || natural.value.width, height: props.page.height || natural.value.height }))
const imageWidth = computed(() => Math.max(100, stageWidth.value - 64) * zoom.value)
watch(() => props.page, () => { zoom.value = 0.5; if (stage.value) stage.value.scrollTo(0, 0) })
watch(source, () => { loaded.value = false; failed.value = false; natural.value = { width: 0, height: 0 }; if (stage.value) stage.value.scrollTo(0, 0) })
function imageLoaded(event: Event): void {
  const image = event.target as HTMLImageElement
  natural.value = { width: image.naturalWidth, height: image.naturalHeight }
  loaded.value = true
}
function changeZoom(amount: number): void { zoom.value = Math.max(0.25, Math.min(4, Math.round((zoom.value + amount) * 100) / 100)) }
function changePage(direction: -1 | 1): void {
  const index = props.pageIndex + direction
  if (index >= 0 && index < props.pageCount) emit('changePage', index)
}
function queryQuestion(id: string): void {
  fullscreen.value = false
  emit('queryQuestion', id)
}
function escape(event: KeyboardEvent): void {
  if (event.key === 'Escape' && fullscreen.value) {
    event.preventDefault(); event.stopImmediatePropagation(); fullscreen.value = false
  }
}
onMounted(() => {
  observer = new ResizeObserver(entries => { stageWidth.value = entries[0]?.contentRect.width || 800 })
  if (stage.value) observer.observe(stage.value)
  window.addEventListener('keydown', escape, true)
})
onBeforeUnmount(() => { observer?.disconnect(); window.removeEventListener('keydown', escape, true) })
</script>

<template>
  <section class="answer-viewer" :class="{ 'is-fullscreen': fullscreen }" aria-label="学生图片查看器">
    <div class="viewer-toolbar">
      <div class="image-modes" role="group" aria-label="图片类型">
        <button v-for="mode in modes" :key="mode.id" :disabled="!imageFor(page, mode.id)" :class="{ active: kind === mode.id }" :aria-pressed="kind === mode.id" @click="kind = mode.id">{{ mode.name }}</button>
      </div>
      <div class="viewer-actions">
        <button class="icon-button" aria-label="缩小图片" :disabled="zoom <= 0.25" @click="changeZoom(-0.25)"><Minus :size="16" /></button>
        <span class="zoom-label">{{ Math.round(zoom * 100) }}%</span>
        <button class="icon-button" aria-label="放大图片" :disabled="zoom >= 4" @click="changeZoom(0.25)"><Plus :size="16" /></button>
        <button class="viewer-text-button" @click="zoom = 1">适合宽度</button>
        <button class="icon-button" :aria-label="fullscreen ? '退出大图' : '全屏看图'" :title="fullscreen ? '退出大图' : '全屏看图'" @click="fullscreen = !fullscreen"><Maximize2 :size="16" /></button>
      </div>
    </div>
    <div v-if="kind === 'questions'" class="box-toolbar">
      <div class="box-options"><label><input v-model="showBoxes" type="checkbox" /><i class="box-swatch question-swatch" />显示题框与题目编号</label><label><input v-model="showAnswerBoxes" type="checkbox" /><i class="box-swatch answer-swatch" />显示答题框</label></div><span>本页 {{ activeBoxes.length }} 个题框 · {{ activeAnswerBoxes.length }} 个答题框 · 点击编号查询题目数据</span>
    </div>
    <div class="image-stage-shell">
    <div ref="stage" class="image-stage">
      <div v-if="!source" class="viewer-message"><Scan :size="28" /><p>本页暂无此类图片</p></div>
      <div v-else-if="failed" class="viewer-message error" role="alert"><AlertCircle :size="28" /><p>图片加载失败，请检查网络或重新查询获取最新地址。</p><button class="viewer-text-button" @click="failed = false">重试加载</button></div>
      <template v-else>
        <div v-if="!loaded" class="viewer-message loading"><LoaderCircle :size="24" class="spin" /><p>正在加载图片…</p></div>
        <div class="answer-sheet" :class="{ pending: !loaded }" :style="{ width: `${imageWidth}px` }">
          <img :key="source" :src="source" :alt="`第 ${page.index} 面${modes.find(mode => mode.id === kind)?.name}`" draggable="false" referrerpolicy="no-referrer" @load="imageLoaded" @error="failed = true" @dblclick="zoom = zoom > 0.5 ? 0.5 : 1" />
          <div v-if="loaded && kind === 'questions' && showAnswerBoxes" class="question-overlay answer-overlay">
            <div v-for="(box, index) in activeAnswerBoxes" :key="`${box.questionId}-${index}`" class="answer-box" :class="{ 'overlaps-question': overlapsQuestion(box) }" :style="boxPercent(box, dimensions.width, dimensions.height)" :aria-label="`题目 ${box.questionId} 的答题框${box.blankIndex ?? ''}`"><span v-if="box.blankIndex !== null" class="answer-box-index">{{ box.blankIndex }}</span></div>
          </div>
          <div v-if="loaded && kind === 'questions' && showBoxes" class="question-overlay">
            <div v-for="(box, index) in activeBoxes" :key="`${box.questionId}-${index}`" class="question-box" :style="boxPercent(box, dimensions.width, dimensions.height)">
              <div class="question-id"><button class="question-link" :title="`查询题目数据 ${box.questionId}`" @click="queryQuestion(box.questionId)"><Search :size="11" />{{ box.questionId }}</button><button class="question-copy" :aria-label="`复制题目编号 ${box.questionId}`" title="复制题目编号" @click="emit('copy', box.questionId)"><Copy :size="11" /></button></div>
            </div>
          </div>
        </div>
      </template>
    </div>
    <template v-if="pageCount > 1">
      <button class="page-arrow page-arrow-left" aria-label="上一面" title="上一面" :disabled="pageIndex === 0" @click="changePage(-1)"><ChevronLeft :size="24" /></button>
      <button class="page-arrow page-arrow-right" aria-label="下一面" title="下一面" :disabled="pageIndex >= pageCount - 1" @click="changePage(1)"><ChevronRight :size="24" /></button>
    </template>
    </div>
    <footer class="viewer-footer"><span>第 {{ page.index }} 面<span v-if="dimensions.width"> · {{ dimensions.width }} × {{ dimensions.height }}</span></span><span>双击图片放大 / 还原<span v-if="fullscreen"> · Esc 退出大图</span></span></footer>
  </section>
</template>

<style scoped>
.answer-viewer { overflow: hidden; border: 1px solid #dcdfe5; border-radius: 7px; background: #fff; }
.answer-viewer.is-fullscreen { position: fixed; inset: 12px; z-index: 90; display: flex; flex-direction: column; box-shadow: 0 0 0 20px #e9ebf1; }
.viewer-toolbar { display: flex; justify-content: space-between; flex-wrap: wrap; align-items: center; gap: 12px; min-height: 56px; padding: 10px 14px; border-bottom: 1px solid #e4e5e9; }
.image-modes, .viewer-actions { display: flex; align-items: center; gap: 4px; }
.image-modes { flex-wrap: wrap; }
.image-modes button { padding: 7px 11px; border: 1px solid transparent; border-radius: 4px; color: #5d6472; font-size: 14px; }
.image-modes button:hover:not(:disabled) { background: #f1f3f8; }
.image-modes button.active { color: #34529b; border-color: #d5ddef; background: #eef2fc; }
.image-modes button:disabled { color: #b1b4bd; }
.viewer-actions { margin-left: auto; }
.viewer-text-button { font-size: 13px; color: #52628a; padding: 6px 9px; border-radius: 4px; }
.viewer-text-button:hover { background: #edf0f7; }
.zoom-label { width: 40px; text-align: center; font: 12px Consolas, monospace; color: #757c8a; }
.image-stage-shell { position: relative; min-height: 0; }
.image-stage { position: relative; height: 70vh; min-height: 440px; max-height: 1000px; overflow: auto; padding: 32px; background: #e9ebef; scrollbar-width: thin; }
.is-fullscreen .image-stage-shell { flex: 1; }
.is-fullscreen .image-stage { height: 100%; min-height: 0; max-height: none; }
.page-arrow { position: absolute; top: 50%; z-index: 3; display: grid; place-items: center; width: 36px; height: 52px; padding: 0; border: 1px solid #c9cfda; border-radius: 6px; background: #ffffffed; color: #4d5970; box-shadow: 0 2px 8px #26324b1a; transform: translateY(-50%); }
.page-arrow-left { left: 10px; }
.page-arrow-right { right: 10px; }
.page-arrow:hover:not(:disabled) { border-color: #9eadd0; background: #edf2fc; color: #304f91; }
.page-arrow:disabled { color: #aab0bb; background: #f7f8fae6; box-shadow: none; }
.answer-sheet { position: relative; margin: 0 auto; box-shadow: 0 3px 16px #2027371a; }
.answer-sheet.pending { visibility: hidden; }
.answer-sheet img { display: block; width: 100%; height: auto; cursor: zoom-in; }
.question-overlay { position: absolute; inset: 0; pointer-events: none; }
.answer-overlay { z-index: 1; }
.question-box { position: absolute; border: 2px solid #d14743; background: #dd4b4405; }
.answer-box { position: absolute; border: 2px solid #2775c6; background: #2775c60a; }
.answer-box.overlaps-question { border-color: transparent; background: transparent; }
.answer-box.overlaps-question::after { content: ''; position: absolute; inset: 2px; border: 2px dashed #2775c6; }
.answer-box.overlaps-question .answer-box-index { left: 2px; top: 2px; border-radius: 3px; }
.answer-box-index { position: absolute; left: -2px; top: -18px; display: inline-flex; align-items: center; justify-content: center; min-width: 18px; height: 17px; padding: 0 4px; border-radius: 3px 3px 0 0; background: #2775c6; color: #fff; font: 11px/17px Consolas, monospace; white-space: nowrap; }
.box-options { display: flex; align-items: center; flex-wrap: wrap; gap: 12px 20px; }
.box-swatch { display: inline-block; width: 12px; height: 10px; border: 2px solid; }
.question-swatch { border-color: #d14743; }
.answer-swatch { border-color: #2775c6; }
.question-id { position: absolute; z-index: 2; right: -2px; top: -24px; display: inline-flex; align-items: stretch; height: 23px; color: #fff; background: #c8423e; border-radius: 3px 3px 0 0; font: 12px Consolas, monospace; white-space: nowrap; pointer-events: auto; }
.question-link, .question-copy { display: inline-flex; align-items: center; justify-content: center; gap: 5px; padding: 2px 7px; }
.question-copy { border-left: 1px solid #ffffff45; }
.question-link:hover, .question-copy:hover { background: #ac322e; }
.box-toolbar { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 10px; padding: 10px 15px; font-size: 13px; color: #727987; border-bottom: 1px solid #e4e5e9; }
.box-toolbar label { display: inline-flex; align-items: center; gap: 6px; color: #4c5362; }
.box-toolbar input { accent-color: #4758c8; }
.viewer-message { display: flex; flex-direction: column; align-items: center; justify-content: center; min-height: 350px; gap: 13px; color: #848b99; font-size: 14px; text-align: center; }
.viewer-message.loading { position: absolute; inset: 0; }
.viewer-message.error { color: #ac5751; }
.viewer-footer { display: flex; justify-content: space-between; gap: 12px; padding: 9px 14px; color: #868c97; font-size: 12px; border-top: 1px solid #dfe2e8; }
@media (max-width: 700px) { .image-stage { padding: 16px; } .viewer-footer { flex-wrap: wrap; } }
</style>
