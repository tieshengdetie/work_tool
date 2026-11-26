<script setup lang="ts">
import { clipboard as systemClipboard, unwrap as unwrapClipboard } from '../../sdk/index'
import { computed, nextTick, onUnmounted, ref, watch } from 'vue'
import { AlertCircle, Check, Clipboard, Image as ImageIcon, LoaderCircle, Search } from '@lucide/vue'
import { desktop, unwrap } from '../../sdk/desktop'
import { extractStudentParams, manualStudentImages, normalizeStudentImages } from '../student-images'
import type { StudentImages } from '../student-images'
import AnswerImageViewer from './AnswerImageViewer.vue'
import { environmentLabel, queryEnvironment } from '../query-environment'
import StudentApiSettings from './StudentApiSettings.vue'
import { requestImages } from '../machine-judge'
import type { RejudgePreview, RejudgeRenderInput } from '../machine-judge'

const props = defineProps<{ rejudgePreview?: RejudgePreview | null }>()
const emit = defineEmits<{ queryQuestion: [questionId: string, scanReqId: string]; saving: [value: boolean] }>()
const renderInput = ref<RejudgeRenderInput | null>(null)
const pendingRenderScan = ref('')
const rawText = ref('')
const scanReqId = ref('')
const homeworkId = ref('')
const result = ref<StudentImages | null>(null)
const resultParams = ref({ scan: '', homework: '' })
const pageIndex = ref(0)
const viewerRevision = ref(0)
const manualOpen = ref(false), manualText = ref(''), manualError = ref('')
const emptyPage = { index: 1, url: '', correctUrl: '', ocrUrl: '', mergedUrl: '', width: 0, height: 0 }
const busy = ref(false)
const error = ref('')
const notice = ref('')
const parseNotice = ref('')
const configured = ref(false), credentialsLoading = ref(true), saving = ref(false)
const apiSettings = ref<InstanceType<typeof StudentApiSettings> | null>(null)
let queryRevision = 0
const currentPage = computed(() => result.value?.pages[pageIndex.value])
const queryBlock = computed(() => {
  if (!/^\d{1,20}$/.test(scanReqId.value)) return 'scan_req_id 必须是 1～20 位数字。'
  if (!/^\d{1,20}$/.test(homeworkId.value)) return 'homework_id 必须是 1～20 位数字。'
  if (credentialsLoading.value) return '正在读取接口认证信息，请稍后重试。'
  if (saving.value) return '正在保存接口认证信息，请稍后重试。'
  if (!configured.value) return '请先保存当前环境的接口认证信息。'
  return ''
})

function loadManualImages(): void {
  manualError.value = ''
  try {
    const images = manualStudentImages(manualText.value)
    queryRevision += 1; busy.value = false
    result.value = images; pageIndex.value = 0; resultParams.value = { scan: '', homework: '' }
    pendingRenderScan.value = ''; manualOpen.value = false
    error.value = ''; notice.value = '已手动载入图片，无需调用学生作答图接口。'
  } catch (reason) { manualError.value = (reason as Error).message }
}

watch(rawText, value => {
  const parsed = extractStudentParams(value)
  scanReqId.value = parsed.scanReqId
  homeworkId.value = parsed.homeworkId
  parseNotice.value = parsed.error || (value.trim() && (!parsed.scanReqId || !parsed.homeworkId) ? '未完整识别两个参数，请在下方补全。' : '')
})
async function clipboard(): Promise<void> {
  error.value = ''
  try { rawText.value = unwrap(await desktop.readClipboard()) }
  catch (reason) { error.value = (reason as Error).message }
}
async function query(event?: KeyboardEvent): Promise<void> {
  if (busy.value || event?.isComposing) return
  error.value = ''; notice.value = ''
  if (queryBlock.value) { error.value = `未发起查询。${queryBlock.value}`; return }
  busy.value = true
  const revision = ++queryRevision
  viewerRevision.value++
  const scan = scanReqId.value, homework = homeworkId.value
  if (!pendingRenderScan.value || pendingRenderScan.value !== scan) renderInput.value = null
  try {
    result.value = null
    const response = unwrap(await desktop.studentImageQuery(scan, homework, queryEnvironment.value))
    if (revision !== queryRevision) return
    result.value = normalizeStudentImages(response)
    resultParams.value = { scan, homework }; pageIndex.value = 0
    pendingRenderScan.value = ''
    if (!result.value.pages.length) notice.value = '接口查询成功，但尚未返回学生作答图片。'
  } catch (reason) {
    if (revision === queryRevision) error.value = reason instanceof Error && reason.message ? reason.message : '查询学生作答图失败，请重试。'
  }
  finally { if (revision === queryRevision) busy.value = false }
}
async function copyId(id: string): Promise<void> {
  try { unwrapClipboard(await systemClipboard.write(id)); notice.value = `已复制题目编号：${id}` }
  catch { error.value = '复制失败，请检查剪贴板权限。' }
}
watch(queryEnvironment, () => {
  queryRevision += 1; busy.value = false; result.value = null; pageIndex.value = 0
  viewerRevision.value++; manualText.value = ''; manualError.value = ''; manualOpen.value = false
  renderInput.value = null; pendingRenderScan.value = ''
  error.value = ''; notice.value = ''
}, { immediate: true, flush: 'sync' })
watch(() => props.rejudgePreview, async preview => {
  if (!preview) return
  queryRevision += 1; busy.value = false; error.value = ''; notice.value = ''
  const parsed = extractStudentParams(preview.requestText)
  // scan_req_id 可为数组；优先从本次实际发送的请求取值，避免编辑后仍使用记录中的旧编号。
  const arrayScan = preview.requestText.match(/"scan_req_id"\s*:\s*\[\s*"?(\d+)/)?.[1] ?? ''
  const scan = parsed.scanReqId || arrayScan || preview.scanReqId
  const originalResult = result.value
  const originalParams = resultParams.value
  rawText.value = preview.requestText
  await nextTick()
  if (props.rejudgePreview?.key !== preview.key) return
  scanReqId.value = scan
  homeworkId.value = parsed.homeworkId
  renderInput.value = { key: preview.key, text: preview.responseText }
  pendingRenderScan.value = scan
  const requestPages = requestImages(preview.requestText)
  if (requestPages) {
    result.value = requestPages; resultParams.value = { scan, homework: parsed.homeworkId }; pageIndex.value = 0
    pendingRenderScan.value = ''
  } else if (scan && originalParams.scan === scan && originalResult?.pages.length) {
    result.value = originalResult; pageIndex.value = 0; pendingRenderScan.value = ''
  } else {
    result.value = null
    if (credentialsLoading.value) {
      await apiSettings.value?.ready()
      if (props.rejudgePreview?.key !== preview.key) return
    }
    if (!queryBlock.value) await query()
    else notice.value = '已接收重批响应。请求中没有原图地址，请补全扫描／作业编号并查询学生作答图，查询成功后会自动渲染。'
  }
  await nextTick()
  if (props.rejudgePreview?.key === preview.key) document.getElementById('student-images-panel')?.querySelector('.answer-viewer')?.scrollIntoView({ block: 'start' })
}, { immediate: true })
onUnmounted(() => { queryRevision += 1 })
</script>

<template>
  <div class="student-lookup">
    <StudentApiSettings ref="apiSettings" :busy="busy" help="粘贴请求 JSON、日志或链接，自动识别查询参数。" @configured="configured = $event" @loading="credentialsLoading = $event" @saving="saving = $event; emit('saving', $event)" />
    <section class="settings-card student-query-form" aria-label="查询条件">
      <div class="section-title"><div><h2>查询条件</h2><p>输入文本后自动提取编号，也支持直接填写。</p></div><button type="button" class="text-button" :disabled="busy" @click="clipboard"><Clipboard :size="15" />读取剪贴板</button></div>
      <label class="field"><span>请求文本</span><textarea v-model="rawText" :disabled="busy" class="request-text" rows="4" spellcheck="false" placeholder='粘贴 JSON 或日志，例如：{"scan_req_id":"411546849004505","homework_id":111014}' /></label>
      <p v-if="parseNotice" class="parse-notice" role="status">{{ parseNotice }}</p>
      <div class="form-grid credential-fields">
        <label class="field"><span>scan_req_id <b>*</b></span><input v-model.trim="scanReqId" :disabled="busy" inputmode="numeric" placeholder="扫描请求编号" required @keydown.enter="query" /></label>
        <label class="field"><span>homework_id <b>*</b></span><input v-model.trim="homeworkId" :disabled="busy" inputmode="numeric" placeholder="作业编号" required @keydown.enter="query" /></label>
      </div>
      <div class="form-actions"><button type="button" class="button primary" :disabled="busy" @click="query()"><LoaderCircle v-if="busy" :size="15" class="spin" /><Search v-else :size="15" />{{ busy ? '正在查询…' : '查询学生作答图' }}</button><span class="fixed-platform">查询模式固定为 0</span></div>
    </section>
    <div v-if="error" class="inline-message error api-error" role="alert"><AlertCircle :size="16" /><pre>{{ error }}</pre></div>
    <div v-if="notice" class="inline-message" role="status"><Check :size="16" />{{ notice }}</div>
    <section class="student-result">
      <div class="result-heading"><div><h2>学生作答图片</h2><p v-if="resultParams.scan && result?.pages.length">{{ environmentLabel(queryEnvironment) }} · 扫描编号 {{ resultParams.scan }} · 作业编号 {{ resultParams.homework }}</p><p v-else>可直接使用单题渲染；手动载入原图后也可使用重批渲染，无需查询接口。</p></div><div class="image-source-actions"><span v-if="result?.pages.length" class="pill">{{ result.pages.length }} 面</span><button class="text-button" :aria-expanded="manualOpen" @click="manualOpen = !manualOpen"><ImageIcon :size="15" />手动载入图片</button></div></div>
      <section v-if="manualOpen" class="manual-images" aria-label="手动载入图片">
        <label class="field"><span>图片地址或 JSON</span><textarea v-model="manualText" rows="3" spellcheck="false" placeholder="每行一页原图地址，或粘贴含 stu_paper_image 的请求／含 student_urls 的图片接口响应 JSON" /></label>
        <p>图片地址按正反页顺序填写；完整图片响应还可载入批改结果图、OCR 图片与题框。</p>
        <p v-if="manualError" class="manual-error" role="alert">{{ manualError }}</p>
        <button type="button" class="button secondary" :disabled="!manualText.trim()" @click="loadManualImages">载入图片</button>
      </section>
      <nav v-if="result?.pages.length" class="page-tabs" aria-label="作答图片页码"><button v-for="(_, index) in result.pages" :key="index" :aria-current="pageIndex === index ? 'page' : undefined" :class="{ active: pageIndex === index }" @click="pageIndex = index"><ImageIcon :size="15" />{{ index === 0 ? '第一面' : index === 1 ? '第二面' : `第 ${index + 1} 面` }}</button></nav>
      <AnswerImageViewer :key="viewerRevision" :render-input="renderInput" :page="currentPage ?? emptyPage" :page-index="pageIndex" :page-count="result?.pages.length ?? 0" :boxes="result?.boxes ?? []" :answer-boxes="result?.answerBoxes ?? []" :page-numbers="result?.pages.map(page => page.index) ?? []" @change-page="pageIndex = $event" @go-to-page="number => { const index = result?.pages.findIndex(page => page.index === number) ?? -1; if (index >= 0) pageIndex = index }" @copy="copyId" @query-question="id => emit('queryQuestion', id, resultParams.scan)" />
    </section>
  </div>
</template>

<style scoped>
.api-error { align-items: flex-start; }
.api-error > svg { flex-shrink: 0; margin-top: 3px; }
.api-error pre { margin: 0; min-width: 0; max-height: 420px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; font: 12px/1.8 Consolas, 'Microsoft YaHei', monospace; user-select: text; }
.credential-fields { margin-top: 18px; }
.request-text { font: 13px/1.8 Consolas, 'Microsoft YaHei', monospace; min-height: 105px; }
.parse-notice { color: #a6783d; font-size: 13px; margin-top: 8px; }
.fixed-platform { color: #8b909c; font-size: 13px; }
.student-result { margin-top: 24px; }
.image-source-actions { display: flex; align-items: center; gap: 12px; flex-shrink: 0; }
.manual-images { padding: 16px; margin-bottom: 12px; border: 1px solid #dce1e9; border-radius: 6px; background: #f8faff; }
.manual-images textarea { font: 12px/1.7 Consolas, 'Microsoft YaHei', monospace; }
.manual-images p { margin: 8px 0 12px; font-size: 12px; line-height: 1.7; color: #788498; }.manual-images .manual-error { color: #b34a45; }
.result-heading { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 14px; }
.result-heading h2 { font-size: 16px; font-weight: 500; }
.result-heading p { color: #888e9a; font: 12px/1.8 Consolas, 'Microsoft YaHei', monospace; margin-top: 6px; }
.page-tabs { display: flex; gap: 8px; margin-bottom: 12px; }
.page-tabs button { display: inline-flex; align-items: center; gap: 7px; padding: 8px 14px; background: #fff; color: #686f7b; border: 1px solid #dfe2e9; border-radius: 5px; font-size: 14px; }
.page-tabs button.active { color: #394f96; border-color: #bdc9e7; background: #edf1fb; }
.student-empty { display: flex; flex-direction: column; align-items: center; gap: 13px; min-height: 220px; padding: 40px 20px; color: #9ba1ac; border: 1px dashed #dcdfe6; border-radius: 7px; }
.student-empty p { font-size: 15px; color: #7b8290; }
.student-empty span { font-size: 13px; text-align: center; }
.form-actions { flex-wrap: wrap; }
</style>
