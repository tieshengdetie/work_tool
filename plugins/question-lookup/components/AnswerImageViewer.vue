<script setup lang="ts">
import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, useId, watch } from 'vue'
import { AlertCircle, ChevronDown, ChevronLeft, ChevronRight, Clipboard, Copy, LoaderCircle, Maximize2, Minus, Play, Plus, Scan, Search, X } from '@lucide/vue'
import type { AnswerPage, QuestionBox, AnswerBox, AnswerImageKind } from '../student-images'
import { boxPercent, defaultImageKind, imageFor } from '../student-images'
import type { JudgeBlank, JudgeResult } from '../machine-judge'
import type { RejudgeRenderInput } from '../machine-judge'
import { judgeLabel, normalizeJudge } from '../machine-judge'
import { desktop, unwrap } from '../../sdk/desktop'
import JudgeMarkSymbol from './JudgeMarkSymbol.vue'
import SingleQuestionRenderer from './SingleQuestionRenderer.vue'

const props = defineProps<{ pages?: AnswerPage[]; pageIndex: number; boxes: QuestionBox[]; answerBoxes: AnswerBox[]; renderInput?: RejudgeRenderInput | null }>()
const emit = defineEmits<{ copy: [id: string]; queryQuestion: [id: string]; changePage: [index: number]; goToPage: [page: number] }>()
const emptyPage = { index: 1, url: '', correctUrl: '', ocrUrl: '', mergedUrl: '', width: 0, height: 0 }
const page = computed(() => props.pages?.[props.pageIndex] ?? emptyPage)
const pageCount = computed(() => props.pages?.length ?? 0)
const kind = ref<AnswerImageKind | 'single-question'>(defaultImageKind(page.value))
const singleMode = computed(() => kind.value === 'single-question')
const singleVisited = ref(false)
const showSingleInput = ref(true)
const showRejudgeInput = ref(true)
const rejudgePanelId = useId()
const zoom = ref(0.5)
const loaded = ref(false)
const failed = ref(false)
const fullscreen = ref(false)
const showBoxes = ref(true)
const showAnswerBoxes = ref(true)
const showJudgements = ref(true)
const showDetails = ref(false)
const expandedDetail = ref('')
const selectedBlank = ref('')
const onlyErrors = ref(false)
const responseText = ref('')
const judgeResult = ref<JudgeResult | null>(null)
const studentIndex = ref(0)
const renderError = ref('')
const renderNotice = ref('')
const judgeBlanks = computed(() => judgeResult.value?.students[studentIndex.value]?.blanks ?? [])
const rejudgeMode = computed(() => kind.value === 'rejudge')
const boxMode = computed(() => kind.value === 'questions')
const activeJudgements = computed(() => judgeBlanks.value.filter(blank => blank.page === page.value.index || (blank.page === null && pageCount.value === 1)))
const detailBlanks = computed(() => judgeBlanks.value.filter(blank => !onlyErrors.value || blank.status !== 'true'))
const counts = computed(() => ({ correct: judgeBlanks.value.filter(b => b.status === 'true').length, wrong: judgeBlanks.value.filter(b => b.status === 'false').length, partial: judgeBlanks.value.filter(b => b.status === 'partial').length }))
const unmapped = computed(() => judgeBlanks.value.filter(blank => !blank.rects.length || (blank.page === null ? pageCount.value !== 1 : !props.pages?.some(page => page.index === blank.page))).length)
function selectMode(nextKind: AnswerImageKind | 'single-question'): void {
  if (nextKind === 'rejudge') showRejudgeInput.value = kind.value === 'rejudge' ? !showRejudgeInput.value : true
  if (nextKind === 'single-question') { singleVisited.value = true; showSingleInput.value = singleMode.value ? !showSingleInput.value : true }
  kind.value = nextKind
}
function renderResponse(): void {
  renderError.value = ''; renderNotice.value = ''
  try {
    const result = normalizeJudge(JSON.parse(responseText.value))
    judgeResult.value = result; studentIndex.value = 0; selectedBlank.value = ''; expandedDetail.value = ''; showJudgements.value = true; onlyErrors.value = false; showDetails.value = false
    renderNotice.value = !page.value.url ? '批改结果已解析，请手动载入学生作答原图，或查询图片后渲染。'
      : result.limited ? '接口返回 isLimit=1，当前批改结果可能不完整。' : '已将重批结果渲染到当前学生原图。'
  } catch (reason) { renderError.value = (reason as Error).message }
}
watch(() => props.renderInput, input => {
  if (!input) return
  responseText.value = input.text; kind.value = 'rejudge'
  renderResponse()
  showRejudgeInput.value = Boolean(renderError.value)
}, { immediate: true })
async function pasteResponse(): Promise<void> {
  renderError.value = ''
  try { responseText.value = unwrap(await desktop.readClipboard()) }
  catch (reason) { renderError.value = (reason as Error).message }
}
function clearResponse(): void {
  responseText.value = ''; judgeResult.value = null; selectedBlank.value = ''; expandedDetail.value = ''; studentIndex.value = 0; showDetails.value = false
  renderError.value = ''; renderNotice.value = ''
}
function focusBlank(blank: JudgeBlank): void {
  selectedBlank.value = blank.id
  expandedDetail.value = blank.id
  kind.value = 'rejudge'; showJudgements.value = true
  if (blank.page !== null && blank.page !== page.value.index) emit('goToPage', blank.page)
  void nextTick(scrollToSelected)
}
function scrollToSelected(): void {
  if (selectedBlank.value) stage.value?.querySelector<HTMLElement>(`[data-judge-id="${selectedBlank.value}"]`)?.scrollIntoView({ block: 'center', inline: 'center', behavior: 'smooth' })
}
function selectMark(blank: JudgeBlank): void {
  selectedBlank.value = blank.id
  expandedDetail.value = blank.id
  if (blank.status === 'true') onlyErrors.value = false
  void nextTick(() => detailList.value?.querySelector<HTMLElement>(`[data-detail-id="${blank.id}"]`)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }))
}
function toggleDetails(): void {
  if (showDetails.value || expandedDetail.value) {
    showDetails.value = false; expandedDetail.value = ''
  } else showDetails.value = true
}
const natural = ref({ width: 0, height: 0 })
const stage = ref<HTMLElement>()
const detailList = ref<HTMLElement>()
const stageWidth = ref(800)
let observer: ResizeObserver | undefined
const modes: { id: AnswerImageKind; name: string }[] = [
  { id: 'merged', name: '批改结果图' }, { id: 'ocr', name: 'OCR 图片' },
  { id: 'questions', name: '题目框图' },
  { id: 'rejudge', name: '重批渲染' },
]
const source = computed(() => kind.value === 'single-question' ? '' : imageFor(page.value, kind.value))
const activeBoxes = computed(() => props.boxes.filter(box => box.page === page.value.index))
const activeAnswerBoxes = computed(() => props.answerBoxes.filter(box => box.page === page.value.index))
function overlapsQuestion(box: AnswerBox): boolean {
  return activeBoxes.value.some(question => question.x === box.x && question.y === box.y
    && question.width === box.width && question.height === box.height)
}
const dimensions = computed(() => ({ width: page.value.width || natural.value.width, height: page.value.height || natural.value.height }))
const imageWidth = computed(() => Math.max(100, stageWidth.value - 64) * zoom.value)
const annotatedBlank = computed(() => activeJudgements.value.find(blank => blank.id === expandedDetail.value && blank.rects.length))
const annotationStyle = computed(() => {
  const rect = annotatedBlank.value?.rects[0]
  if (!rect || !dimensions.value.width || !dimensions.value.height) return {}
  const scale = imageWidth.value / dimensions.value.width
  const width = Math.min(320, imageWidth.value - 16)
  const left = Math.max(8, Math.min(rect.x * scale, imageWidth.value - width - 8))
  const below = (dimensions.value.height - rect.y - rect.height) * scale >= 220
  return {
    left: `${left}px`,
    ...(below ? { top: `calc(${(rect.y + rect.height) / dimensions.value.height * 100}% + 12px)` }
      : { bottom: `calc(${(dimensions.value.height - rect.y) / dimensions.value.height * 100}% + 12px)` }),
  }
})
// 只在载入新的一组图片时选择默认类型，翻页缺图时保留当前标签。
watch(() => props.pages, pages => {
  if (pages?.length && !singleMode.value && !rejudgeMode.value) kind.value = defaultImageKind(page.value)
})
watch(page, () => {
  zoom.value = 0.5
  if (page.value.url && judgeResult.value) renderNotice.value = judgeResult.value.limited ? '接口返回 isLimit=1，当前批改结果可能不完整。' : '已将重批结果渲染到当前学生原图。'
  if (stage.value) stage.value.scrollTo(0, 0)
})
watch(source, () => { loaded.value = false; failed.value = false; natural.value = { width: 0, height: 0 }; if (stage.value) stage.value.scrollTo(0, 0) })
function imageLoaded(event: Event): void {
  const image = event.target as HTMLImageElement
  natural.value = { width: image.naturalWidth, height: image.naturalHeight }
  loaded.value = true
  void nextTick(scrollToSelected)
}
function changeZoom(amount: number): void { zoom.value = Math.max(0.25, Math.min(4, Math.round((zoom.value + amount) * 100) / 100)) }
function changePage(direction: -1 | 1): void {
  const index = props.pageIndex + direction
  if (index >= 0 && index < pageCount.value) emit('changePage', index)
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
onActivated(() => { if (stage.value) observer?.observe(stage.value); window.addEventListener('keydown', escape, true) })
onDeactivated(() => { observer?.disconnect(); window.removeEventListener('keydown', escape, true) })
onBeforeUnmount(() => { observer?.disconnect(); window.removeEventListener('keydown', escape, true) })
</script>

<template>
  <section class="answer-viewer" :class="{ 'is-fullscreen': fullscreen, 'is-rejudge': rejudgeMode }" aria-label="学生图片查看器">
    <div class="viewer-toolbar">
      <div class="image-modes" role="group" aria-label="图片类型">
        <button v-for="mode in modes" :key="mode.id" :class="{ active: kind === mode.id }" :aria-pressed="kind === mode.id" :aria-expanded="mode.id === 'rejudge' ? rejudgeMode && showRejudgeInput : undefined" :aria-controls="mode.id === 'rejudge' ? rejudgePanelId : undefined" :title="mode.id === 'rejudge' ? (rejudgeMode && showRejudgeInput ? '收起 JSON 输入区' : '展开 JSON 输入区') : undefined" @click="selectMode(mode.id)">{{ mode.name }}<ChevronDown v-if="mode.id === 'rejudge'" class="rejudge-toggle-chevron" :class="{ expanded: rejudgeMode && showRejudgeInput }" :size="12" aria-hidden="true" /></button>
        <button :class="{ active: singleMode }" :aria-pressed="singleMode" :aria-expanded="singleMode && showSingleInput" :title="singleMode && showSingleInput ? '收起单题 JSON 输入区' : '展开单题 JSON 输入区'" @click="selectMode('single-question')">单题 OCR 与题框<ChevronDown class="rejudge-toggle-chevron" :class="{ expanded: singleMode && showSingleInput }" :size="12" aria-hidden="true" /></button>
      </div>
      <div class="viewer-actions">
        <button class="icon-button" aria-label="缩小图片" :disabled="zoom <= 0.25" @click="changeZoom(-0.25)"><Minus :size="16" /></button>
        <span class="zoom-label">{{ Math.round(zoom * 100) }}%</span>
        <button class="icon-button" aria-label="放大图片" :disabled="zoom >= 4" @click="changeZoom(0.25)"><Plus :size="16" /></button>
        <button class="viewer-text-button" @click="zoom = 1">适合宽度</button>
        <button class="icon-button" :aria-label="fullscreen ? '退出大图' : '全屏看图'" :title="fullscreen ? '退出大图' : '全屏看图'" @click="fullscreen = !fullscreen"><Maximize2 :size="16" /></button>
      </div>
    </div>
    <section v-if="rejudgeMode" v-show="showRejudgeInput" :id="rejudgePanelId" class="rejudge-input" aria-label="重批 JSON 渲染">
      <div class="rejudge-heading"><div><h3>重批渲染</h3><p>粘贴重批接口响应 JSON，将结果绘制到当前学生的作答原图。</p></div><button class="text-button" @click="pasteResponse"><Clipboard :size="14" />粘贴剪贴板</button></div>
      <label class="field"><span class="sr-only">重批响应 JSON</span><textarea v-model="responseText" rows="4" spellcheck="false" aria-label="重批响应 JSON" placeholder="粘贴完整重批响应 JSON，或其包含 judges / judge 的 data 对象" /></label>
      <div class="rejudge-actions"><button class="button primary" :disabled="!responseText.trim()" @click="renderResponse"><Play :size="14" />渲染到当前原图</button><button class="button secondary" :disabled="!responseText && !judgeResult" @click="clearResponse">清空渲染</button><label v-if="judgeResult && judgeResult.students.length > 1">结果中的学生 <select v-model.number="studentIndex" @change="selectedBlank = ''; expandedDetail = ''"><option v-for="student in judgeResult.students" :key="student.index" :value="student.index">第 {{ student.index + 1 }} 位</option></select></label><span v-if="judgeResult">共 {{ judgeBlanks.length }} 空</span></div>
      <p v-if="renderError" class="rejudge-error" role="alert">{{ renderError }}</p>
      <p v-if="renderNotice" class="rejudge-notice" role="status">{{ renderNotice }}</p>
      <p v-if="unmapped" class="rejudge-error">{{ unmapped }} 空缺少有效坐标或对应页码，未在原图上显示。</p>
      <p v-if="judgeResult && !judgeBlanks.length" class="rejudge-notice">当前响应没有 correctPerProcess 逐空批改结果。</p>
    </section>
    <div v-if="boxMode" class="box-toolbar">
      <div class="box-options"><label><input v-model="showBoxes" type="checkbox" /><i class="box-swatch question-swatch" />显示题框与题目编号</label><label><input v-model="showAnswerBoxes" type="checkbox" /><i class="box-swatch answer-swatch" />显示答题框</label><label v-if="rejudgeMode && judgeBlanks.length"><input v-model="showJudgements" type="checkbox" />显示本次批改</label></div><span>本页 {{ activeBoxes.length }} 个题框 · {{ activeAnswerBoxes.length }} 个答题框</span>
    </div>
    <SingleQuestionRenderer v-if="singleVisited" v-show="singleMode" :zoom="zoom" :show-input="showSingleInput" @zoom="zoom = $event" />
    <div v-show="!singleMode" class="viewer-body" :class="{ 'with-judgements': rejudgeMode && judgeBlanks.length }">
    <div class="image-stage-shell">
    <div ref="stage" class="image-stage">
      <div v-if="!source" class="viewer-message"><Scan :size="28" /><p>{{ pageCount ? '本页暂无此类图片，可手动载入完整图片响应补充。' : '选择“单题 OCR 与题框”直接粘贴 JSON，或手动载入图片后查看。' }}</p></div>
      <div v-else-if="failed" class="viewer-message error" role="alert"><AlertCircle :size="28" /><p>图片加载失败，请检查网络或重新查询获取最新地址。</p><button class="viewer-text-button" @click="failed = false">重试加载</button></div>
      <template v-else>
        <div v-if="!loaded" class="viewer-message loading"><LoaderCircle :size="24" class="spin" /><p>正在加载图片…</p></div>
        <div class="answer-sheet" :class="{ pending: !loaded }" :style="{ width: `${imageWidth}px`, '--judge-symbol-width': `${imageWidth * 0.03}px` }">
          <img :key="source" :src="source" :alt="`第 ${page.index} 面${modes.find(mode => mode.id === kind)?.name}`" draggable="false" referrerpolicy="no-referrer" @load="imageLoaded" @error="failed = true" @dblclick="zoom = zoom > 0.5 ? 0.5 : 1" />
          <div v-if="loaded && boxMode && showAnswerBoxes" class="question-overlay answer-overlay">
            <div v-for="(box, index) in activeAnswerBoxes" :key="`${box.questionId}-${index}`" class="answer-box" :class="{ 'overlaps-question': overlapsQuestion(box) }" :style="boxPercent(box, dimensions.width, dimensions.height)" :aria-label="`题目 ${box.questionId} 的答题框${box.blankIndex ?? ''}`"><span v-if="box.blankIndex !== null" class="answer-box-index">{{ box.blankIndex }}</span></div>
          </div>
          <div v-if="loaded && boxMode && showBoxes" class="question-overlay">
            <div v-for="(box, index) in activeBoxes" :key="`${box.questionId}-${index}`" class="question-box" :style="boxPercent(box, dimensions.width, dimensions.height)">
              <div class="question-id"><button class="question-link" :title="`查询题目数据 ${box.questionId}`" @click="queryQuestion(box.questionId)"><Search :size="11" />{{ box.questionId }}</button><button class="question-copy" :aria-label="`复制题目编号 ${box.questionId}`" title="复制题目编号" @click="emit('copy', box.questionId)"><Copy :size="11" /></button></div>
            </div>
          </div>
          <div v-if="loaded && rejudgeMode && showJudgements" class="question-overlay judgement-overlay">
            <template v-for="blank in activeJudgements" :key="blank.id">
              <button v-for="(rect, index) in blank.rects" :key="index" class="judge-mark" :class="[`judge-${blank.status}`, { selected: selectedBlank === blank.id }]" :data-judge-id="blank.id" :style="boxPercent({ ...rect, questionId: '', page: page.index }, dimensions.width, dimensions.height)" :title="`第 ${blank.blankId} 空 · ${judgeLabel(blank.status)}\n正确答案：${blank.correctAnswer || '未返回'}\n错因：${blank.reason || '未返回'}`" :aria-label="`第 ${blank.blankId} 空，${judgeLabel(blank.status)}，查看正确答案与错因`" @click="selectMark(blank)"><JudgeMarkSymbol :status="blank.status" /></button>
            </template>
            <section v-if="annotatedBlank" class="judge-annotation" :style="annotationStyle" role="note" aria-label="所选空的正确答案与错因">
              <header><strong>{{ judgeLabel(annotatedBlank.status) }} · 批改详情</strong><button class="icon-button" aria-label="关闭试卷批改详情" @click="expandedDetail = ''"><X :size="14" /></button></header>
              <div class="annotation-content"><p><b>正确答案</b><span>{{ annotatedBlank.correctAnswer || '未返回正确答案' }}</span></p><p><b>错因</b><span>{{ annotatedBlank.reason || '未返回错因' }}</span></p></div>
            </section>
          </div>
        </div>
      </template>
    </div>
    <template v-if="pageCount > 1">
      <button class="page-arrow page-arrow-left" aria-label="上一面" title="上一面" :disabled="pageIndex === 0" @click="changePage(-1)"><ChevronLeft :size="24" /></button>
      <button class="page-arrow page-arrow-right" aria-label="下一面" title="下一面" :disabled="pageIndex >= pageCount - 1" @click="changePage(1)"><ChevronRight :size="24" /></button>
    </template>
    </div>
    <aside v-if="rejudgeMode && judgeBlanks.length" class="judgement-details" aria-label="本次逐空批改详情">
      <header><strong>本次批改</strong><div class="judge-detail-controls"><button class="judge-detail-toggle" :aria-pressed="Boolean(showDetails || expandedDetail)" @click="toggleDetails">{{ showDetails || expandedDetail ? '隐藏答案与错因' : '显示答案与错因' }}</button><label><input v-model="onlyErrors" type="checkbox" />只看错 / 半对</label></div></header>
      <p class="judge-counts"><span class="judge-true"><JudgeMarkSymbol status="true" /> {{ counts.correct }}</span><span class="judge-false"><JudgeMarkSymbol status="false" /> {{ counts.wrong }}</span><span class="judge-partial"><JudgeMarkSymbol status="partial" /> {{ counts.partial }} 半对</span></p>
      <div ref="detailList" class="judge-detail-list">
        <button v-for="blank in detailBlanks" :key="blank.id" class="judge-detail" :data-detail-id="blank.id" :class="{ selected: selectedBlank === blank.id }" @click="focusBlank(blank)">
          <strong :class="`judge-${blank.status}`"><JudgeMarkSymbol :status="blank.status" /> 第 {{ blank.blankId }} 空 · {{ judgeLabel(blank.status) }}</strong><small>子题 {{ blank.subQuestion }} · {{ blank.page === null ? '页码未提供' : `第 ${blank.page} 面` }}<template v-if="!blank.rects.length"> · 无有效坐标</template></small><span v-if="showDetails || expandedDetail === blank.id" class="judge-detail-fields"><span><b>正确答案：</b>{{ blank.correctAnswer || '未返回正确答案' }}</span><span><b>错因：</b>{{ blank.reason || '未返回错因' }}</span></span>
        </button>
        <p v-if="!detailBlanks.length" class="judge-empty">没有错误或半对结果。</p>
      </div>
    </aside>
    </div>
    <footer v-show="!singleMode" class="viewer-footer"><span><template v-if="pageCount">第 {{ page.index }} 面</template><template v-else>尚未载入整卷图片</template><span v-if="dimensions.width"> · {{ dimensions.width }} × {{ dimensions.height }}</span></span><span>双击图片放大 / 还原<span v-if="fullscreen"> · Esc 退出大图</span></span></footer>
  </section>
</template>

<style scoped>
.answer-viewer { overflow: hidden; border: 1px solid #dcdfe5; border-radius: 7px; background: #fff; }
.rejudge-input { padding: 16px; border-bottom: 1px solid #dce1e9; background: #f8faff; }
.rejudge-heading { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 10px; }.rejudge-heading h3 { font-size: 14px; color: #3d4f78; }.rejudge-heading p { margin-top: 6px; color: #7c8597; font-size: 12px; line-height: 1.6; }
.rejudge-input textarea { font: 12px/1.7 Consolas, 'Microsoft YaHei', monospace; min-height: 90px; max-height: 240px; }.rejudge-input .field { margin: 0; }
.rejudge-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-top: 10px; }.rejudge-actions label { display: flex; align-items: center; gap: 6px; font-size: 12px; color: #6d788d; }.rejudge-actions select { width: auto; }.rejudge-actions > span { color: #788498; font-size: 12px; }
.rejudge-error, .rejudge-notice { margin-top: 9px; font-size: 12px; line-height: 1.7; overflow-wrap: anywhere; white-space: pre-wrap; }.rejudge-error { color: #b34a45; }.rejudge-notice { color: #64758f; }
.is-fullscreen .rejudge-input { max-height: 35vh; overflow: auto; flex-shrink: 0; }
.sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
.viewer-body { display: flex; min-height: 0; }
.viewer-body > .image-stage-shell { flex: 1; min-width: 0; }
.is-fullscreen .viewer-body { flex: 1; }
.judgement-overlay { z-index: 3; }
.judge-mark { position: absolute; padding: 0; border: 1px dashed currentColor; background: transparent; pointer-events: auto; min-height: 2px; }
.answer-viewer.is-rejudge .judge-mark { color: #269b62; border-color: #269b62; }
.judge-mark > .judge-symbol { position: absolute; left: calc(100% + var(--judge-symbol-width) * 0.1); top: 50%; transform: translateY(-50%); width: var(--judge-symbol-width); height: auto; aspect-ratio: 3 / 2; color: #c8322b; pointer-events: none; }
.judge-mark.selected { border: 2px dashed currentColor; background: #f2c14b22; outline: 3px solid #f2c14b70; }
.judge-annotation { position: absolute; z-index: 5; width: min(320px, calc(100% - 16px)); border: 1px solid #dbafa9; border-left: 3px solid #c8322b; border-radius: 5px; background: #fffdfa; color: #5a3d36; box-shadow: 0 4px 16px #47271c24; pointer-events: auto; font-size: 12px; }
.judge-annotation header { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 7px 10px; border-bottom: 1px solid #f0dfd7; color: #b53029; }
.judge-annotation header strong { font-size: 12px; }.judge-annotation .icon-button { width: 24px; height: 24px; }
.annotation-content { max-height: 150px; overflow: auto; padding: 9px 12px; }
.annotation-content p { display: flex; flex-direction: column; gap: 3px; line-height: 1.7; overflow-wrap: anywhere; white-space: pre-wrap; }
.annotation-content p + p { margin-top: 8px; }.annotation-content b { color: #a55145; font-size: 11px; font-weight: 500; }
.judge-true { color: #16804c; }.judge-false { color: #c33d39; }.judge-partial { color: #a76b10; }.judge-unknown { color: #737b8b; }
.judgement-details { width: 280px; flex-shrink: 0; border-left: 1px solid #dce1e9; display: flex; flex-direction: column; max-height: 70vh; background: #fbfcfe; }
.is-fullscreen .judgement-details { max-height: none; }
.judgement-details header { display: flex; justify-content: space-between; align-items: center; gap: 8px; padding: 14px 12px 8px; font-size: 13px; }
.judgement-details header > strong { flex-shrink: 0; white-space: nowrap; }
.judge-detail-controls { display: flex; align-items: center; gap: 6px; }
.judge-detail-controls label { white-space: nowrap; }
.judge-detail-toggle { padding: 4px 6px; border: 1px solid #d5ddef; border-radius: 4px; background: #fff; color: #34529b; font-size: 11px; line-height: 1.5; white-space: nowrap; }
.judge-detail-toggle:hover, .judge-detail-toggle[aria-pressed="true"] { background: #eef2fc; border-color: #a9b9dd; }
.judgement-details label { display: flex; align-items: center; gap: 4px; font-size: 11px; color: #6b7380; }
.judge-counts { display: flex; gap: 16px; padding: 4px 12px 12px; font-size: 12px; }
.judge-detail-list { overflow: auto; min-height: 0; padding: 0 8px 12px; }
.judge-detail { display: block; text-align: left; width: 100%; border: 1px solid #e0e5ed; background: #fff; border-radius: 5px; padding: 10px; margin-bottom: 7px; overflow-wrap: anywhere; }
.judge-detail.selected { border-color: #526baf; box-shadow: inset 3px 0 #526baf; background: #f2f5fd; }
.judge-detail strong, .judge-detail small { display: block; font-size: 12px; }.judge-detail small { color: #89909d; margin-top: 5px; }
.judge-detail-fields, .judge-detail-fields > span { display: block; font-size: 12px; line-height: 1.7; margin-top: 7px; color: #535d6e; white-space: pre-wrap; }.judge-detail-fields b { font-weight: 500; color: #96604c; }
.judge-empty { padding: 15px; color: #89909d; font-size: 12px; }
@media(max-width: 900px) { .viewer-body.with-judgements { flex-direction: column; }.judgement-details { width: 100%; max-height: 260px; border-left: 0; border-top: 1px solid #dce1e9; }.is-fullscreen .judgement-details { max-height: 220px; } }
.answer-viewer.is-fullscreen { position: fixed; inset: 12px; z-index: 90; display: flex; flex-direction: column; box-shadow: 0 0 0 20px #e9ebf1; }
.viewer-toolbar { display: flex; justify-content: space-between; flex-wrap: wrap; align-items: center; gap: 12px; min-height: 56px; padding: 10px 14px; border-bottom: 1px solid #e4e5e9; }
.image-modes, .viewer-actions { display: flex; align-items: center; gap: 4px; }
.image-modes { flex-wrap: wrap; }
.image-modes button { padding: 7px 11px; border: 1px solid transparent; border-radius: 4px; color: #5d6472; font-size: 14px; }
.image-modes button:hover:not(:disabled) { background: #f1f3f8; }
.image-modes button.active { color: #34529b; border-color: #d5ddef; background: #eef2fc; }
.rejudge-toggle-chevron { display: inline-block; margin-left: 5px; vertical-align: middle; }.rejudge-toggle-chevron.expanded { transform: rotate(180deg); }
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
