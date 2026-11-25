<script setup lang="ts">
import { clipboard, unwrap as unwrapClipboard } from '../../sdk/index'
import { computed, nextTick, onActivated, onDeactivated, onMounted, onUnmounted, ref, watch } from 'vue'
import { AlertCircle, ArrowLeft, Braces, Check, Clipboard, Copy, ExternalLink, Image as ImageIcon, LoaderCircle, Search, Settings2 } from '@lucide/vue'
import type { QuestionLookup as Lookup, QuestionQueryTarget } from '../../../src/shared/types'
import { desktop, unwrap } from '../../sdk/desktop'
import { pageActive } from '../../sdk/page-activity'
import JsonTree from '../../sdk/components/JsonTree.vue'
import JsonWorkbench from '../../sdk/components/JsonWorkbench.vue'
import StudentAnswerLookup from './StudentAnswerLookup.vue'
import TaskDataLookup from './TaskDataLookup.vue'
import QueryEnvironmentSwitch from './QueryEnvironmentSwitch.vue'
import QuestionEndpointSettings from './QuestionEndpointSettings.vue'
import MachineJudgeRequest from './MachineJudgeRequest.vue'
import { rowId, rowRequest } from '../machine-judge'
import type { RejudgePreview } from '../machine-judge'
import { environmentLabel, queryEnvironment } from '../query-environment'

const props = defineProps<{ detached?: boolean; feature?: string }>()
const emit = defineEmits<{ back: [] }>()
const pluginActive = ref(true)
const active = computed(() => pluginActive.value && pageActive.value)
const activeTab = ref<'questions' | 'images' | 'tasks'>(props.feature === 'answers' ? 'images' : props.feature === 'tasks' ? 'tasks' : 'questions')
const rejudgePreview = ref<RejudgePreview | null>(null)
let previewKey = 0
function renderRejudge(payload: Omit<RejudgePreview, 'key'>): void {
  rejudgePreview.value = { ...payload, key: ++previewKey }
  imagesVisited.value = true; activeTab.value = 'images'
}
const rejudgeRequest = ref<{ request?: unknown; key: number; question: string; scan: string } | null>(null)
let rejudgeKey = 0
function openRejudge(row?: Record<string, unknown>): void {
  rejudgeRequest.value = { request: row ? rowRequest(row) : undefined, key: ++rejudgeKey,
    question: rowId(row, 'question_id') || lookup.value?.questionId || questionId.value,
    scan: rowId(row, 'scan_req_id') || lookup.value?.scanReqId || scanReqId.value }
  hoverPreview.value = null
  void nextTick().then(() => document.getElementById('machine-judge-request')?.scrollIntoView({ block: 'start', behavior: 'smooth' }))
}
const imagesVisited = ref(activeTab.value === 'images')
const tasksVisited = ref(activeTab.value === 'tasks')
const endpointSettingsOpen = ref(false)
const endpointConfigurationBusy = ref(false)
const apiConfigurationBusy = ref(false)
const taskConfigurationBusy = ref(false)
const configurationBusy = computed(() => endpointConfigurationBusy.value || apiConfigurationBusy.value || taskConfigurationBusy.value)
const questionId = ref('')
const scanReqId = ref('')
const lookup = ref<Lookup | null>(null)
const busy = ref<QuestionQueryTarget | ''>('')
const error = ref('')
const notice = ref('')
const expanded = ref<Record<string, boolean>>({})
const showProcessed = ref(false)
const showJudge = ref(false)
const editorOpen = ref(false)
const editorText = ref('')
const editorTitle = ref('JSON 编辑器')
const copied = ref(false)
const previewExpanded = ref(false)
const previewInteracting = ref(false)
const hoverPreview = ref<{ kind: 'json' | 'image'; value: string; title: string; x: number; y: number } | null>(null)
const previewJson = computed(() => {
  if (hoverPreview.value?.kind !== 'json') return null
  try { return JSON.parse(hoverPreview.value.value) as unknown } catch { return null }
})
let previewTimer: ReturnType<typeof setTimeout> | undefined
let copyTimer: ReturnType<typeof setTimeout> | undefined
let queryRevision = 0
let clipboardRevision = 0
let disposed = false, initialClipboardRead = false
watch(queryEnvironment, () => {
  rejudgePreview.value = null
  rejudgeRequest.value = null
  queryRevision += 1; clipboardRevision += 1
  busy.value = ''; lookup.value = null; error.value = ''; notice.value = ''
  showProcessed.value = false; showJudge.value = false; expanded.value = {}
  hoverPreview.value = null; editorOpen.value = false
}, { flush: 'sync' })
const hasAny = computed(() => Boolean(lookup.value?.processed.length || lookup.value?.judge.length))
const columns = (rows: Record<string, unknown>[]): string[] => Array.from(new Set(rows.flatMap(row => Object.keys(row))))

function readId(text: string, key: string): string {
  const token = key === 'question_id' ? 'question[\\s_-]*id' : 'scan[\\s_-]*req[\\s_-]*id'
  const match = text.match(new RegExp(`["'\\x60]?${token}["'\\x60]?\\s*(?:[:=：]|\\b)\\s*["']?(\\d+)`, 'i'))
  return match?.[1] ?? ''
}
function parseClipboard(text: string): { question: string; scan: string } {
  const cleaned = text.replace(/[\u200b\ufeff]/g, '')
  const variants = [cleaned, cleaned.replace(/\\(["'])/g, '$1')]
  try { variants.push(decodeURIComponent(cleaned)) } catch { /* 剪贴板文本不一定是 URL 编码 */ }
  return variants.reduce((found, value) => ({
    question: found.question || readId(value, 'question_id'),
    scan: found.scan || readId(value, 'scan_req_id'),
  }), { question: '', scan: '' })
}
async function lookupClipboard(): Promise<void> {
  if (disposed || !active.value) return
  const revision = ++clipboardRevision
  error.value = ''; notice.value = ''
  try {
    const text = unwrap(await desktop.readClipboard())
    if (disposed || !active.value || revision !== clipboardRevision) return
    const parsed = parseClipboard(text)
    if (!parsed.question && !parsed.scan) { notice.value = '剪贴板中没有识别到 question_id 或 scan_req_id，请手动填写。'; return }
    if (!parsed.question) { scanReqId.value = parsed.scan; notice.value = '已识别 scan_req_id，请再填写 question_id。'; return }
    questionId.value = parsed.question; scanReqId.value = parsed.scan
    lookup.value = null; showProcessed.value = false; showJudge.value = false
    if (parsed.scan) await query('both')
    else await query('processed')
  } catch (reason) { if (revision === clipboardRevision) error.value = reason instanceof Error ? reason.message : '无法读取剪贴板，请手动填写编号' }
}
function mergeLookup(target: QuestionQueryTarget, result: Lookup): void {
  const previous = lookup.value
  const sameQuestion = previous?.questionId === result.questionId
  const sameScan = sameQuestion && previous?.scanReqId === result.scanReqId
  lookup.value = {
    ...result,
    processed: target === 'judge' && sameQuestion ? previous.processed : result.processed,
    judge: target === 'processed' && sameScan ? previous.judge : result.judge,
  }
  showProcessed.value = target !== 'judge' || (sameQuestion && showProcessed.value)
  showJudge.value = target !== 'processed' || (sameScan && showJudge.value)
  expanded.value = {}
}
async function query(target: QuestionQueryTarget): Promise<boolean> {
  error.value = ''; notice.value = ''
  const question = questionId.value.trim()
  const scan = scanReqId.value.trim()
  if (!/^\d+$/.test(question)) { error.value = 'question_id 必须是数字'; return false }
  if (scan && !/^\d+$/.test(scan)) { error.value = 'scan_req_id 必须是数字'; return false }
  if (target === 'judge' && !scan) { error.value = '查询 judge_req_resps 前请填写 scan_req_id'; return false }
  const revision = ++queryRevision
  busy.value = target
  try {
    const result = unwrap(await desktop.questionQuery(question, scan || undefined, target, queryEnvironment.value))
    if (revision !== queryRevision) return false
    mergeLookup(target, result)
    return true
  } catch (reason) {
    if (revision === queryRevision) error.value = reason instanceof Error ? reason.message : '查询失败，请检查接口地址设置'
    return false
  } finally { if (revision === queryRevision) busy.value = '' }
}
async function queryFromImage(question: string, scan: string): Promise<void> {
  clipboardRevision += 1
  questionId.value = question
  scanReqId.value = scan
  lookup.value = null
  showProcessed.value = false
  showJudge.value = false
  expanded.value = {}
  hoverPreview.value = null
  activeTab.value = 'questions'
  void nextTick().then(() => document.getElementById('question-query-panel')?.scrollIntoView({ block: 'start' }))
  await query(scan ? 'both' : 'processed')
}
function display(value: unknown): string {
  if (value === null || value === undefined) return 'NULL'
  if (typeof value === 'object') return JSON.stringify(value, null, 2)
  return String(value)
}
function jsonText(value: unknown): string | null {
  if (value && typeof value === 'object') return JSON.stringify(value, null, 2)
  if (typeof value !== 'string') return null
  const text = value.trim()
  if (!text.startsWith('{') && !text.startsWith('[')) return null
  try { return JSON.stringify(JSON.parse(text), null, 2) } catch { return null }
}
function isJsonCell(value: unknown): boolean { return jsonText(value) !== null }
function compactCell(value: unknown): string {
  const formatted = jsonText(value)
  return formatted ? formatted.replace(/\s+/g, ' ').trim() : display(value)
}
function imageUrl(value: unknown, key: string): string | null {
  if (typeof value !== 'string' || !/^https?:\/\//i.test(value)) return null
  const normalized = value.trim().replace(/\\\//g, '/').replace(/^['"]|['"]$/g, '')
  if (/image|picture|图片|封面|头像|url/i.test(key) || /\.(?:png|jpe?g|gif|webp|svg|bmp)(?:[?#].*)?$/i.test(normalized)) return normalized
  return null
}
function cellId(prefix: string, rowIndex: number, key: string): string { return `${prefix}-${rowIndex}-${key}` }
function showCellPreview(event: MouseEvent, value: unknown, key: string): void {
  const json = jsonText(value)
  const image = imageUrl(value, key)
  if (!json && !image) return
  if (previewTimer) clearTimeout(previewTimer)
  const kind = image ? 'image' : 'json'
  const gap = 14
  // 根据鼠标周围的可用空间决定预览面板大小和方向，避免空间不足时被顶到窗口顶部。
  const desiredWidth = kind === 'image' ? 760 : 820
  const desiredHeight = kind === 'image' ? 640 : 680
  const availableRight = window.innerWidth - event.clientX - gap - 16
  const availableLeft = event.clientX - gap - 16
  const useRight = availableRight >= availableLeft
  const width = Math.min(desiredWidth, Math.max(360, Math.max(availableRight, availableLeft)), window.innerWidth - 32)
  const availableBelow = window.innerHeight - event.clientY - gap - 16
  const availableAbove = event.clientY - gap - 16
  const useBelow = availableBelow >= availableAbove
  const height = Math.min(desiredHeight, Math.max(260, Math.max(useBelow ? availableBelow : availableAbove, 260)), window.innerHeight - 32)
  const x = useRight
    ? Math.min(event.clientX + gap, window.innerWidth - width - 16)
    : Math.max(16, event.clientX - width - gap)
  const y = useBelow
    ? Math.min(event.clientY + gap, window.innerHeight - height - 16)
    : Math.max(16, event.clientY - height - gap)
  previewExpanded.value = false
  hoverPreview.value = { kind, value: image ?? json ?? '', title: key, x, y }
}
function hideCellPreview(): void {
  if (previewInteracting.value) return
  previewTimer = setTimeout(() => {
    if (!previewInteracting.value) {
      hoverPreview.value = null
      previewExpanded.value = false
    }
  }, 180)
}
function keepCellPreview(): void { if (previewTimer) clearTimeout(previewTimer) }
function togglePreviewSize(): void { previewExpanded.value = !previewExpanded.value }
function beginPreviewInteraction(): void {
  previewInteracting.value = true
  keepCellPreview()
}
function endPreviewInteraction(event?: PointerEvent): void {
  previewInteracting.value = false
  if (!event || !hoverPreview.value) return
  const element = document.elementFromPoint(event.clientX, event.clientY)
  if (element?.closest('.cell-preview')) return
  hideCellPreview()
}
function toggle(key: string): void { expanded.value[key] = !expanded.value[key] }
function openJsonEditor(value: unknown, key: string): void {
  const formatted = jsonText(value)
  if (!formatted) return
  if (previewTimer) clearTimeout(previewTimer)
  hoverPreview.value = null
  previewInteracting.value = false
  editorText.value = formatted
  editorTitle.value = `${key} · JSON 编辑器`
  copied.value = false
  editorOpen.value = true
}
function handleCellClick(value: unknown, key: string, id: string): void {
  if (isJsonCell(value)) openJsonEditor(value, key)
  else toggle(id)
}
async function copyText(value: string): Promise<void> {
  try {
    unwrapClipboard(await clipboard.write(value))
  } catch {
    const textarea = document.createElement('textarea')
    textarea.value = value; textarea.style.position = 'fixed'; textarea.style.opacity = '0'
    document.body.appendChild(textarea); textarea.select(); document.execCommand('copy'); textarea.remove()
  }
  copied.value = true
  clearTimeout(copyTimer)
  copyTimer = setTimeout(() => { copied.value = false }, 1500)
}
function closeEditor(): void { editorOpen.value = false }
function handleEditorKey(event: KeyboardEvent): void {
  if (event.key === 'Escape' && editorOpen.value) closeEditor()
}
function openSettings(): void { endpointSettingsOpen.value = !endpointSettingsOpen.value }
let listenersAttached = false
function activate(): void {
  pluginActive.value = true
  if (listenersAttached) return
  listenersAttached = true
  window.addEventListener('keydown', handleEditorKey)
  window.addEventListener('pointerup', endPreviewInteraction)
  void initializeClipboard()
}
function deactivate(): void {
  pluginActive.value = false
  clipboardRevision++
  listenersAttached = false
  window.removeEventListener('keydown', handleEditorKey)
  window.removeEventListener('pointerup', endPreviewInteraction)
  clearTimeout(copyTimer); clearTimeout(previewTimer)
  hoverPreview.value = null; previewInteracting.value = false; copied.value = false
}
onMounted(activate)
onActivated(activate)
onDeactivated(deactivate)
async function initializeClipboard(): Promise<void> {
  if (disposed || !active.value || initialClipboardRead) return
  initialClipboardRead = true
  await nextTick()
    // 打开面板时主窗口可能还在切换焦点，短暂重试可以避免错过刚打开插件时的剪贴板内容。
    for (let attempt = 0; attempt < 3 && !questionId.value && !disposed && active.value; attempt += 1) {
      await lookupClipboard()
      if (questionId.value) break
      await new Promise(resolve => setTimeout(resolve, 150))
    }
}
watch(active, value => { if (value) void initializeClipboard() })
onUnmounted(() => { disposed = true; queryRevision++; deactivate() })
</script>

<template>
  <section class="plugin-page question-page">
    <div class="plugin-toolbar"><button v-if="!props.detached" class="text-button" @click="emit('back')"><ArrowLeft :size="15" />返回应用列表</button><span v-else>独立应用窗口</span><button class="text-button" :disabled="configurationBusy" @click="openSettings"><Settings2 :size="14" />接口地址设置</button><button v-if="!props.detached" class="text-button" @click="emit('back')"><ExternalLink :size="14" />关闭</button></div>
    <header class="page-heading"><div><h1>题目数据查询</h1><p>查询题目数据、学生作答图片、批改结果与任务学生列表。</p></div><button v-if="activeTab === 'questions'" class="button secondary" :disabled="!!busy" @click="lookupClipboard"><Clipboard :size="15" />读取剪贴板</button></header>
    <QueryEnvironmentSwitch :disabled="configurationBusy" />
    <QuestionEndpointSettings v-if="endpointSettingsOpen" :environment="queryEnvironment" :api="desktop" @busy="endpointConfigurationBusy = $event" />
    <nav class="lookup-tabs settings-nav" role="tablist" aria-label="查询类型">
      <button id="student-images-tab" role="tab" :aria-selected="activeTab === 'images'" aria-controls="student-images-panel" :class="{ active: activeTab === 'images' }" @click="activeTab = 'images'; imagesVisited = true">学生作答图查询</button>
      <button id="question-query-tab" role="tab" :aria-selected="activeTab === 'questions'" aria-controls="question-query-panel" :class="{ active: activeTab === 'questions' }" @click="activeTab = 'questions'">题目数据查询</button>
      <button id="task-query-tab" role="tab" :aria-selected="activeTab === 'tasks'" aria-controls="task-query-panel" :class="{ active: activeTab === 'tasks' }" @click="activeTab = 'tasks'; tasksVisited = true">任务数据查询</button>
    </nav>
    <div v-show="activeTab === 'questions'" id="question-query-panel" role="tabpanel" aria-labelledby="question-query-tab">
    <div class="plugin-notice"><Search :size="16" /><p>支持 question_id=…、scan_req_id=… 这样的 JSON、日志或链接文本。只有 question_id 时只查询 processed_data。</p></div>
    <form class="settings-card lookup-input-card" @submit.prevent="query(scanReqId.trim() ? 'both' : 'processed')">
      <div class="section-title"><div><h2>查询条件</h2><p>也可以手动填写编号。</p></div><span class="pill">只读查询</span></div>
      <div class="form-grid"><label class="field"><span>question_id <b>*</b></span><input v-model.trim="questionId" inputmode="numeric" placeholder="例如 409185873957146" /></label><label class="field"><span>scan_req_id</span><input v-model.trim="scanReqId" inputmode="numeric" placeholder="可选，例如 411517018933147" /></label></div>
      <div class="form-actions">
        <button type="submit" class="button primary" :disabled="!!busy || !questionId">
          <LoaderCircle v-if="busy === (scanReqId ? 'both' : 'processed')" :size="15" class="spin" /><Search v-else :size="15" />
          {{ scanReqId ? '查询全部' : '查询处理数据' }}
        </button>
        <button v-if="scanReqId" type="button" class="button secondary" :disabled="!!busy || !questionId" @click="query('processed')">
          <LoaderCircle v-if="busy === 'processed'" :size="15" class="spin" /><Search v-else :size="15" />只查处理数据
        </button>
        <button type="button" class="button secondary" :disabled="!!busy || !questionId || !scanReqId" @click="query('judge')">
          <LoaderCircle v-if="busy === 'judge'" :size="15" class="spin" /><Search v-else :size="15" />查询判题结果
        </button>
        <button type="button" class="button secondary" :disabled="!!busy" @click="lookupClipboard"><Clipboard :size="15" />重新读取剪贴板</button>
      </div>
    </form>
    <div v-if="error" class="inline-message error" role="alert"><AlertCircle :size="16" />{{ error }}</div>
    <div v-if="notice" class="inline-message" role="status"><Clipboard :size="16" />{{ notice }}</div>
    <div class="judge-entry"><button class="text-button" @click="openRejudge()"><Settings2 :size="15" />手动重批</button><span>也可点击记录旁的「重新批改」，请求当前环境的重批接口。</span></div>
    <template v-if="lookup">
      <div class="lookup-summary"><span>{{ environmentLabel(queryEnvironment) }}</span><span>question_id：{{ lookup.questionId }}</span><span v-if="lookup.scanReqId">scan_req_id：{{ lookup.scanReqId }}</span><span v-else>未查询 judge_req_resps</span></div>
      <section v-if="showProcessed" class="settings-card result-card"><div class="section-title"><div><h2>processed_data</h2><p>{{ lookup.processed.length }} 条记录 · 横向滚动查看字段</p></div></div><div v-if="lookup.processed.length" class="lookup-table-wrap"><table class="lookup-table"><thead><tr><th class="row-judge-action">操作</th><th v-for="key in columns(lookup.processed)" :key="key">{{ key }}</th></tr></thead><tbody><tr v-for="(row, rowIndex) in lookup.processed" :key="`processed-${rowIndex}`"><td class="row-judge-action"><button v-if="rowRequest(row) != null" class="text-button" @click="openRejudge(row)">重新批改</button><span v-else class="row-no-request">无 RequestJson</span></td><td v-for="key in columns(lookup.processed)" :key="key"><button class="lookup-value" :class="{ expanded: expanded[cellId('processed', rowIndex, key)], 'json-value': isJsonCell(row[key]), 'image-value': !!imageUrl(row[key], key) }" @mouseenter="showCellPreview($event, row[key], key)" @mouseleave="hideCellPreview" @click="handleCellClick(row[key], key, cellId('processed', rowIndex, key))" :title="isJsonCell(row[key]) ? '点击打开 JSON 编辑器' : display(row[key])"><Braces v-if="isJsonCell(row[key])" :size="13" /><ImageIcon v-else-if="imageUrl(row[key], key)" :size="13" /><span>{{ compactCell(row[key]) }}</span></button></td></tr></tbody></table></div><div v-else class="result-empty">没有找到 processed_data 记录。</div></section>
      <section v-if="showJudge && lookup.scanReqId" class="settings-card result-card"><div class="section-title"><div><h2>judge_req_resps</h2><p>{{ lookup.judge.length }} 条记录 · 横向滚动查看字段</p></div></div><div v-if="lookup.judge.length" class="lookup-table-wrap"><table class="lookup-table"><thead><tr><th class="row-judge-action">操作</th><th v-for="key in columns(lookup.judge)" :key="key">{{ key }}</th></tr></thead><tbody><tr v-for="(row, rowIndex) in lookup.judge" :key="`judge-${rowIndex}`"><td class="row-judge-action"><button v-if="rowRequest(row) != null" class="text-button" @click="openRejudge(row)">重新批改</button><span v-else class="row-no-request">无 RequestJson</span></td><td v-for="key in columns(lookup.judge)" :key="key"><button class="lookup-value" :class="{ expanded: expanded[cellId('judge', rowIndex, key)], 'json-value': isJsonCell(row[key]), 'image-value': !!imageUrl(row[key], key) }" @mouseenter="showCellPreview($event, row[key], key)" @mouseleave="hideCellPreview" @click="handleCellClick(row[key], key, cellId('judge', rowIndex, key))" :title="isJsonCell(row[key]) ? '点击打开 JSON 编辑器' : display(row[key])"><Braces v-if="isJsonCell(row[key])" :size="13" /><ImageIcon v-else-if="imageUrl(row[key], key)" :size="13" /><span>{{ compactCell(row[key]) }}</span></button></td></tr></tbody></table></div><div v-else class="result-empty">没有找到 judge_req_resps 记录。</div></section>
      <div v-if="!hasAny" class="result-empty standalone">没有找到匹配记录，请检查编号和查询环境。</div>
    </template>
    <MachineJudgeRequest v-if="rejudgeRequest" id="machine-judge-request" :key="rejudgeRequest.key" :request="rejudgeRequest.request" :question-id="rejudgeRequest.question" :scan-req-id="rejudgeRequest.scan" @close="rejudgeRequest = null" @render="renderRejudge" />
    </div>
    <div v-if="imagesVisited" v-show="activeTab === 'images'" id="student-images-panel" role="tabpanel" aria-labelledby="student-images-tab"><StudentAnswerLookup :rejudge-preview="rejudgePreview" @query-question="queryFromImage" @saving="apiConfigurationBusy = $event" /></div>
    <div v-if="tasksVisited" v-show="activeTab === 'tasks'" id="task-query-panel" role="tabpanel" aria-labelledby="task-query-tab"><TaskDataLookup :active="active && activeTab === 'tasks'" @saving="taskConfigurationBusy = $event" /></div>
  </section>
  <div v-if="hoverPreview" class="cell-preview" :class="[`cell-preview-${hoverPreview.kind}`, { 'cell-preview-expanded': previewExpanded }]" :style="{ left: `${hoverPreview.x}px`, top: `${hoverPreview.y}px` }" @mouseenter="keepCellPreview" @mouseleave="hideCellPreview" @pointerdown="beginPreviewInteraction" @pointerup="endPreviewInteraction">
    <div class="cell-preview-title"><span>{{ hoverPreview.title }}</span><button v-if="hoverPreview.kind === 'json'" class="preview-copy" @click.stop="copyText(hoverPreview.value)"><Check v-if="copied" :size="13" /> <Copy v-else :size="13" />{{ copied ? '已复制' : '复制 JSON' }}</button></div>
    <img v-if="hoverPreview.kind === 'image'" :src="hoverPreview.value" alt="图片预览" title="双击放大或缩小，拖动右下角调整大小" @dblclick.stop="togglePreviewSize" />
    <div v-else class="cell-preview-json-content"><JsonTree :key="`${hoverPreview.title}:${hoverPreview.value}`" :value="previewJson" wrap /></div>
  </div>
  <div v-if="editorOpen" class="json-editor-backdrop" role="dialog" aria-modal="true" aria-label="JSON 编辑器">
    <JsonWorkbench :initial-text="editorText" :title="editorTitle" closable @close="closeEditor" />
  </div>
</template>

<style scoped>
.judge-entry { display: flex; align-items: center; flex-wrap: wrap; gap: 12px; margin-bottom: 14px; }.judge-entry > span { font-size: 12px; color: #89909d; }.lookup-table .row-judge-action { position: sticky; left: 0; z-index: 2; background: #fafbfd; min-width: 110px; padding: 10px 12px; box-shadow: 1px 0 #e1e5ed; }.lookup-table th.row-judge-action { z-index: 3; }.row-no-request { font-size: 11px; color: #a0a5af; }
.question-page { width: 100%; max-width: none; }
.question-page .settings-card, .question-page .plugin-notice { max-width: none; }
.lookup-input-card { padding-bottom: 20px; }
.lookup-input-card .form-actions { flex-wrap: wrap; }
.lookup-summary { display: flex; flex-wrap: wrap; gap: 8px 18px; margin: 5px 0 12px; color: #6d7180; font-size: 13px; }
.result-card { overflow: hidden; }
.lookup-table-wrap { width: 100%; overflow-x: auto; border: 1px solid #e5e6eb; border-radius: 6px; background: #fafafd; }
.lookup-table { width: max-content; min-width: 100%; border-collapse: collapse; table-layout: auto; }
.lookup-table th { position: sticky; top: 0; z-index: 1; padding: 10px 12px; color: #5f6475; background: #f2f3f8; border-bottom: 1px solid #dfe1e8; font-size: 13px; font-weight: 600; text-align: left; white-space: nowrap; }
.lookup-table td { max-width: 360px; padding: 0; border-bottom: 1px solid #e9e9ee; color: #363944; font-size: 13px; vertical-align: top; }
.lookup-table tr:last-child td { border-bottom: 0; }
.lookup-table tbody tr:hover td { background: #f5f6fc; }
.lookup-value { display: flex; align-items: center; gap: 6px; width: 100%; max-width: 360px; padding: 10px 12px; text-align: left; color: inherit; font-size: 13px; line-height: 1.6; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; overflow-wrap: anywhere; }
.lookup-value > span { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.lookup-value.json-value { color: #4d5fae; cursor: pointer; }
.lookup-value.image-value { color: #346f78; }
.lookup-value:hover { color: #4758c8; background: #f7f8fe; }
.lookup-value.expanded { white-space: pre-wrap; word-break: break-word; }
.result-empty { padding: 25px 12px; color: #8b8e98; font-size: 13px; }
.result-empty.standalone { background: #fff; border: 1px solid #e7e7eb; border-radius: 8px; }
.cell-preview { position: fixed; z-index: 70; width: min(820px, calc(100vw - 32px)); min-width: 320px; min-height: 180px; max-width: calc(100vw - 32px); max-height: min(680px, calc(100vh - 32px)); padding: 14px; overflow: auto; resize: both; background: #fff; border: 1px solid #cfd6e2; border-radius: 9px; box-shadow: 0 18px 48px #18233a38; pointer-events: auto; }
.cell-preview-image { width: min(760px, calc(100vw - 32px)); }
.cell-preview-json { display: flex; flex-direction: column; overflow: hidden; }
.cell-preview-json-content { flex: 1; min-height: 0; overflow: auto; }
.cell-preview-expanded { left: 50% !important; top: 50% !important; width: min(1100px, calc(100vw - 32px)) !important; max-height: calc(100vh - 32px); transform: translate(-50%, -50%); }
.cell-preview-title { display: flex; flex-shrink: 0; align-items: center; justify-content: space-between; gap: 12px; min-height: 24px; margin-bottom: 7px; color: #50566b; font-size: 12px; font-weight: 600; }
.cell-preview img { display: block; width: 100%; max-height: min(610px, calc(100vh - 100px)); object-fit: contain; border-radius: 5px; background: #f3f4f7; cursor: zoom-in; }
.cell-preview-expanded img { max-height: calc(100vh - 100px); cursor: zoom-out; }
.preview-copy { display: inline-flex; align-items: center; gap: 4px; padding: 3px 6px; color: #5364c5; border-radius: 4px; font-size: 12px; }
.preview-copy:hover { background: #eef0fb; }
.json-editor-backdrop { position: fixed; inset: 0; z-index: 50; display: flex; flex-direction: column; padding: 12px; background: #e9ebf1; }
@media (max-width: 680px) { .lookup-field { grid-template-columns: 120px minmax(0, 1fr); } }
</style>
