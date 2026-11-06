<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, watch } from 'vue'
import { AlertCircle, Check, Clipboard, Image as ImageIcon, LoaderCircle, Save, Search, Settings2 } from '@lucide/vue'
import { desktop, unwrap } from '../api'
import { extractStudentParams, manualStudentImages, normalizeStudentImages, tokenIdentity } from '../student-images'
import type { StudentImages } from '../student-images'
import AnswerImageViewer from './AnswerImageViewer.vue'
import { environmentLabel, queryEnvironment } from '../query-environment'
import { extractCurlCredentials } from '../curl-headers'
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
const configured = ref(false)
const settingsOpen = ref(false)
const credentialsLoading = ref(true)
const saving = ref(false)
const token = ref('')
const userId = ref('')
const userType = ref('100')
const platform = ref('4')
const authMode = ref<'manual' | 'curl'>('manual')
const curlText = ref('')
const curlFeedback = ref('')
const curlValid = ref(false)
let queryRevision = 0
let profileRevision = 0
let credentialsTask: Promise<void> = Promise.resolve()
const currentPage = computed(() => result.value?.pages[pageIndex.value])
const canQuery = computed(() => /^\d{1,20}$/.test(scanReqId.value) && /^\d{1,20}$/.test(homeworkId.value) && configured.value && !credentialsLoading.value && !saving.value)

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
watch(token, value => {
  if (authMode.value === 'curl') return
  const identity = tokenIdentity(value)
  if (identity) { userId.value = identity.userId; userType.value = identity.userType }
}, { flush: 'sync' })
watch(curlText, value => {
  const parsed = extractCurlCredentials(value)
  curlValid.value = parsed.ok
  curlFeedback.value = value.trim() ? parsed.ok ? '已提取四个请求头，请确认下方信息后保存。' : parsed.error : ''
  if (parsed.ok) {
    token.value = parsed.input.token; userId.value = parsed.input.userId
    userType.value = parsed.input.userType; platform.value = parsed.input.platform
  }
}, { flush: 'sync' })
async function curlClipboard(): Promise<void> {
  const revision = profileRevision
  try {
    const text = unwrap(await desktop.readClipboard())
    if (revision === profileRevision) curlText.value = text
  } catch (reason) { if (revision === profileRevision) curlFeedback.value = (reason as Error).message }
}
async function clipboard(): Promise<void> {
  error.value = ''
  try { rawText.value = unwrap(await desktop.readClipboard()) }
  catch (reason) { error.value = (reason as Error).message }
}
async function saveCredentials(): Promise<void> {
  if (authMode.value === 'curl' && !curlValid.value) {
    const parsed = extractCurlCredentials(curlText.value)
    if (!parsed.ok) curlFeedback.value = parsed.error
    return
  }
  saving.value = true; error.value = ''; notice.value = ''
  emit('saving', true)
  try {
    unwrap(await desktop.saveStudentApi({ token: token.value, userId: userId.value, userType: userType.value, platform: platform.value }, queryEnvironment.value))
    configured.value = true; settingsOpen.value = false; token.value = ''
    curlText.value = ''; authMode.value = 'manual'
    notice.value = '接口认证信息已加密保存到本机，重新安装后仍会保留。'
  } catch (reason) { error.value = (reason as Error).message }
  finally { saving.value = false; emit('saving', false) }
}
async function query(): Promise<void> {
  error.value = ''; notice.value = ''
  if (!canQuery.value) { error.value = '请填写两个数字编号，并先保存接口认证信息。'; return }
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
  } catch (reason) { if (revision === queryRevision) error.value = (reason as Error).message }
  finally { if (revision === queryRevision) busy.value = false }
}
async function copyId(id: string): Promise<void> {
  try { await navigator.clipboard.writeText(id); notice.value = `已复制题目编号：${id}` }
  catch { error.value = '复制失败，请检查剪贴板权限。' }
}
async function loadCredentials(): Promise<void> {
  const revision = ++profileRevision
  credentialsLoading.value = true; configured.value = false; settingsOpen.value = false
  token.value = ''; userId.value = ''; userType.value = '100'; platform.value = '4'
  curlText.value = ''; curlFeedback.value = ''; authMode.value = 'manual'
  try {
    const profile = unwrap(await desktop.studentApiProfile(queryEnvironment.value))
    if (revision !== profileRevision) return
    configured.value = profile.configured; userId.value = profile.userId; userType.value = profile.userType; platform.value = profile.platform ?? '4'
    settingsOpen.value = !profile.configured
  } catch (reason) { if (revision === profileRevision) { error.value = (reason as Error).message; settingsOpen.value = true } }
  finally { if (revision === profileRevision) credentialsLoading.value = false }
}
watch(queryEnvironment, () => {
  queryRevision += 1; busy.value = false; result.value = null; pageIndex.value = 0
  viewerRevision.value++; manualText.value = ''; manualError.value = ''; manualOpen.value = false
  renderInput.value = null; pendingRenderScan.value = ''
  error.value = ''; notice.value = ''
  credentialsTask = loadCredentials()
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
      await credentialsTask
      if (props.rejudgePreview?.key !== preview.key) return
    }
    if (canQuery.value) await query()
    else notice.value = '已接收重批响应。请求中没有原图地址，请补全扫描／作业编号并查询学生作答图，查询成功后会自动渲染。'
  }
  await nextTick()
  if (props.rejudgePreview?.key === preview.key) document.getElementById('student-images-panel')?.querySelector('.answer-viewer')?.scrollIntoView({ block: 'start' })
}, { immediate: true })
onUnmounted(() => { queryRevision += 1; profileRevision += 1 })
</script>

<template>
  <div class="student-lookup">
    <div class="student-heading"><p>粘贴请求 JSON、日志或链接，自动识别查询参数。</p><button class="text-button" :disabled="credentialsLoading" @click="settingsOpen = !settingsOpen"><Settings2 :size="15" />接口认证<span class="auth-status" :class="{ ready: configured }">{{ credentialsLoading ? '读取中' : configured ? '已配置' : '未配置' }}</span></button></div>
    <section v-if="settingsOpen" class="settings-card api-settings" aria-label="接口认证设置">
      <div class="section-title"><div><h2>{{ environmentLabel(queryEnvironment) }} · 接口认证</h2><p>两个环境的认证信息分别加密保存在当前电脑。过期后在这里更新。</p></div></div>
      <div class="auth-input-modes" role="group" aria-label="认证填写方式"><button type="button" :disabled="saving" :aria-pressed="authMode === 'manual'" :class="{ active: authMode === 'manual' }" @click="authMode = 'manual'">手动填写</button><button type="button" :disabled="saving" :aria-pressed="authMode === 'curl'" :class="{ active: authMode === 'curl' }" @click="authMode = 'curl'">粘贴 cURL</button></div>
      <form @submit.prevent="saveCredentials">
        <div v-if="authMode === 'curl'" class="curl-import">
          <div class="curl-heading"><span>自动提取 token、user_id、user_type 和 platform</span><button type="button" class="text-button" :disabled="saving" @click="curlClipboard"><Clipboard :size="14" />从剪贴板粘贴 cURL</button></div>
          <label class="field"><span>cURL 请求</span><textarea v-model="curlText" :disabled="saving" class="request-text" rows="5" spellcheck="false" autocomplete="off" autocapitalize="off" maxlength="262144" placeholder="粘贴从浏览器复制的 cURL 请求，支持 Bash、CMD 和 PowerShell 格式" /></label>
          <p v-if="curlFeedback" class="curl-feedback" :class="{ valid: curlValid }" role="status">{{ curlFeedback }}</p>
        </div>
        <label class="field"><span>接口令牌</span><input v-model="token" type="password" autocomplete="new-password" spellcheck="false" :placeholder="configured ? '已保存；留空保留原令牌' : '粘贴接口请求中的 token'" /><small>{{ authMode === 'curl' ? '以下字段来自 cURL 请求头，可修改后保存。' : '粘贴令牌后会自动识别用户编号和用户类型，也可以手动填写。' }}</small></label>
        <div class="form-grid credential-fields api-credential-fields"><label class="field"><span>用户编号</span><input v-model="userId" inputmode="numeric" placeholder="请求头中的 user_id" required /></label><label class="field"><span>用户类型</span><input v-model="userType" inputmode="numeric" placeholder="请求头中的 user_type" required /></label><label class="field"><span>platform <b>*</b></span><input v-model.trim="platform" :disabled="saving" inputmode="numeric" placeholder="请求头中的 platform，默认 4" required pattern="[0-9]{1,10}" maxlength="10" title="platform 必须是 1～10 位数字" /><small>按当前环境保存，接口请求使用已保存的值。</small></label></div>
        <div class="form-actions"><button class="button primary" :disabled="saving || credentialsLoading || busy || (authMode === 'curl' && !curlValid)"><LoaderCircle v-if="saving" :size="15" class="spin" /><Save v-else :size="15" />保存认证信息</button></div>
      </form>
    </section>
    <form class="settings-card student-query-form" @submit.prevent="query">
      <div class="section-title"><div><h2>查询条件</h2><p>输入文本后自动提取编号，也支持直接填写。</p></div><button type="button" class="text-button" :disabled="busy" @click="clipboard"><Clipboard :size="15" />读取剪贴板</button></div>
      <label class="field"><span>请求文本</span><textarea v-model="rawText" :disabled="busy" class="request-text" rows="4" spellcheck="false" placeholder='粘贴 JSON 或日志，例如：{"scan_req_id":"411546849004505","homework_id":111014}' /></label>
      <p v-if="parseNotice" class="parse-notice" role="status">{{ parseNotice }}</p>
      <div class="form-grid credential-fields"><label class="field"><span>scan_req_id <b>*</b></span><input v-model.trim="scanReqId" :disabled="busy" inputmode="numeric" placeholder="扫描请求编号" required pattern="[0-9]{1,20}" /></label><label class="field"><span>homework_id <b>*</b></span><input v-model.trim="homeworkId" :disabled="busy" inputmode="numeric" placeholder="作业编号" required pattern="[0-9]{1,20}" /></label></div>
      <div class="form-actions"><button class="button primary" :disabled="busy || !canQuery"><LoaderCircle v-if="busy" :size="15" class="spin" /><Search v-else :size="15" />{{ busy ? '正在查询…' : '查询学生作答图' }}</button><span class="fixed-platform">查询模式固定为 0</span></div>
    </form>
    <div v-if="error" class="inline-message error api-error" role="alert"><AlertCircle :size="16" /><pre>{{ error }}</pre></div>
    <div v-if="notice" class="inline-message" role="status"><Check :size="16" />{{ notice }}</div>
    <section class="student-result">
      <div class="result-heading"><div><h2>学生作答图片</h2><p v-if="resultParams.scan && result?.pages.length">{{ environmentLabel(queryEnvironment) }} · 扫描编号 {{ resultParams.scan }} · 作业编号 {{ resultParams.homework }}</p><p v-else>可直接使用单题渲染；手动载入原图后也可使用重批渲染，无需查询接口。</p></div><div class="image-source-actions"><span v-if="result?.pages.length" class="pill">{{ result.pages.length }} 面</span><button class="text-button" :aria-expanded="manualOpen" @click="manualOpen = !manualOpen"><ImageIcon :size="15" />手动载入图片</button></div></div>
      <form v-if="manualOpen" class="manual-images" aria-label="手动载入图片" @submit.prevent="loadManualImages">
        <label class="field"><span>图片地址或 JSON</span><textarea v-model="manualText" rows="3" spellcheck="false" placeholder="每行一页原图地址，或粘贴含 stu_paper_image 的请求／含 student_urls 的图片接口响应 JSON" /></label>
        <p>图片地址按正反页顺序填写；完整图片响应还可载入批改结果图、OCR 图片与题框。</p>
        <p v-if="manualError" class="manual-error" role="alert">{{ manualError }}</p>
        <button class="button secondary" :disabled="!manualText.trim()">载入图片</button>
      </form>
      <nav v-if="result?.pages.length" class="page-tabs" aria-label="作答图片页码"><button v-for="(page, index) in result.pages" :key="index" :aria-current="pageIndex === index ? 'page' : undefined" :class="{ active: pageIndex === index }" @click="pageIndex = index"><ImageIcon :size="15" />{{ index === 0 ? '第一面' : index === 1 ? '第二面' : `第 ${index + 1} 面` }}</button></nav>
      <AnswerImageViewer :key="viewerRevision" :render-input="renderInput" :page="currentPage ?? emptyPage" :page-index="pageIndex" :page-count="result?.pages.length ?? 0" :boxes="result?.boxes ?? []" :answer-boxes="result?.answerBoxes ?? []" :page-numbers="result?.pages.map(page => page.index) ?? []" @change-page="pageIndex = $event" @go-to-page="number => { const index = result?.pages.findIndex(page => page.index === number) ?? -1; if (index >= 0) pageIndex = index }" @copy="copyId" @query-question="id => emit('queryQuestion', id, resultParams.scan)" />
    </section>
  </div>
</template>

<style scoped>
.student-heading { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 12px; margin: 0 0 18px; }
.api-error { align-items: flex-start; }
.api-error > svg { flex-shrink: 0; margin-top: 3px; }
.api-error pre { margin: 0; min-width: 0; max-height: 420px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; font: 12px/1.8 Consolas, 'Microsoft YaHei', monospace; user-select: text; }
.student-heading p { color: #757a85; font-size: 14px; }
.auth-status { color: #9398a4; padding: 1px 6px; background: #eeeff3; border-radius: 3px; font-size: 12px; }
.auth-status.ready { color: #52628a; background: #e9edf7; }
.credential-fields { margin-top: 18px; }
.auth-input-modes { display: flex; gap: 6px; margin-bottom: 18px; }
.auth-input-modes button { padding: 7px 14px; border: 1px solid #dfe2e9; border-radius: 5px; background: #fff; color: #686f7b; font-size: 13px; }
.auth-input-modes button.active { color: #394f96; border-color: #bdc9e7; background: #edf1fb; }
.curl-import { margin-bottom: 20px; }
.curl-heading { display: flex; justify-content: space-between; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 12px; color: #757a85; font-size: 13px; }
.curl-feedback { margin-top: 8px; font-size: 13px; color: #a6783d; }
.curl-feedback.valid { color: #52628a; }
.api-credential-fields { grid-template-columns: repeat(3, minmax(0, 1fr)); }
@media (max-width: 700px) { .api-credential-fields { grid-template-columns: 1fr; } }
.api-settings { border-color: #d8dfed; background: #fcfdff; }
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
