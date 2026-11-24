<script setup lang="ts">
import { clipboard, unwrap as unwrapClipboard } from '../../sdk/index'
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { AlertCircle, Check, Clipboard, Copy, Image as ImageIcon, LoaderCircle, Play, Save, X } from '@lucide/vue'
import { desktop, unwrap } from '../../sdk/desktop'
import { environmentLabel, queryEnvironment } from '../query-environment'
import { requestBody } from '../machine-judge'
import JsonTree from '../../sdk/components/JsonTree.vue'

const props = defineProps<{ request?: unknown; questionId: string; scanReqId: string }>()
const emit = defineEmits<{ close: []; render: [payload: { requestText: string; responseText: string; scanReqId: string }] }>()
const defaultHost = 'http://localhost:8993'
const host = ref(defaultHost)
const requestText = ref('')
const response = ref<unknown>(null)
const responseText = ref('')
const executedRequest = ref('')
const error = ref('')
const notice = ref('')
const busy = ref(false)
const saving = ref(false)
const loading = ref(true)
let disposed = false

async function saveHost(): Promise<void> {
  saving.value = true; error.value = ''; notice.value = ''
  try {
    const selectedHost = host.value.trim() || defaultHost
    const url = new URL(selectedHost)
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.search || url.hash) throw new Error('请填写 HTTP/HTTPS host，可带路径前缀，不包含账号或查询参数')
    unwrap(await desktop.pluginSet('question-lookup', `machine-judge-host.${queryEnvironment.value}`, selectedHost))
    host.value = selectedHost
    if (!disposed) notice.value = '当前环境的重批 host 已保存，点击记录旁的「重新批改」即可请求。'
  } catch (reason) { if (!disposed) error.value = (reason as Error).message }
  finally { if (!disposed) saving.value = false }
}
async function execute(): Promise<void> {
  error.value = ''; notice.value = ''
  let body: string
  try {
    body = requestBody(requestText.value)
  } catch (reason) { error.value = (reason as Error).message; return }
  busy.value = true; response.value = null; responseText.value = ''
  try {
    const payload = unwrap(await desktop.machineJudge(host.value.trim() || defaultHost, body))
    if (disposed) return
    response.value = payload; responseText.value = JSON.stringify(payload, null, 2)
    executedRequest.value = body
    notice.value = '重批完成。点击「重批渲染」可直接查看学生原图上的批改结果。'
  } catch (reason) { if (!disposed) error.value = (reason as Error).message }
  finally { if (!disposed) busy.value = false }
}
async function copyResponse(): Promise<void> {
  try { unwrapClipboard(await clipboard.write(responseText.value)); notice.value = '已复制完整重批响应 JSON。' }
  catch { error.value = '复制失败，请检查剪贴板权限。' }
}
async function pasteRequest(): Promise<void> {
  error.value = ''
  try { requestText.value = unwrap(await desktop.readClipboard()) }
  catch (reason) { if (!disposed) error.value = (reason as Error).message }
}
onMounted(async () => {
  try {
    if (props.request != null) requestText.value = requestBody(props.request)
    const stored = unwrap(await desktop.pluginGet('question-lookup', `machine-judge-host.${queryEnvironment.value}`))
    if (disposed) return
    if (typeof stored === 'string' && stored.trim()) host.value = stored
    loading.value = false
    if (host.value && requestText.value) await execute()
  } catch (reason) { if (!disposed) error.value = (reason as Error).message }
  finally { if (!disposed) loading.value = false }
})
onBeforeUnmount(() => { disposed = true })
</script>

<template>
  <section class="judge-request settings-card" aria-label="重新批改请求">
    <header class="request-heading"><div><h2>重新批改</h2><p>{{ environmentLabel(queryEnvironment) }}<template v-if="questionId"> · 题目 {{ questionId }}</template><template v-if="scanReqId"> · 扫描 {{ scanReqId }}</template></p></div><button class="icon-button" aria-label="关闭重批请求" @click="emit('close')"><X :size="18" /></button></header>
    <div class="request-controls">
      <label class="field"><span>重批接口 host</span><input v-model.trim="host" aria-label="重批接口 host" :disabled="busy || loading || saving" placeholder="留空默认 http://localhost:8993" /><small>POST /v2/recognize/machine/Judge/public · 无需认证 · 未配置时使用本地 8993 端口</small></label>
      <button class="button secondary" :disabled="busy || loading || saving" @click="saveHost"><Save :size="14" />保存 host</button>
      <button class="button primary" :disabled="busy || loading || !requestText.trim()" @click="execute"><LoaderCircle v-if="busy" :size="15" class="spin" /><Play v-else :size="15" />{{ busy ? '正在重批…' : '执行重批' }}</button>
    </div>
    <section class="request-body" aria-label="本次 RequestJson"><header><label for="judge-request-json">本次 RequestJson</label><button class="text-button" :disabled="busy || loading" @click="pasteRequest"><Clipboard :size="14" />粘贴剪贴板</button></header><label class="field"><textarea id="judge-request-json" v-model="requestText" :disabled="busy || loading" rows="4" aria-label="重批请求 RequestJson" placeholder="支持手动编辑，或粘贴新的 RequestJson 后执行重批" spellcheck="false" /></label></section>
    <div v-if="error" class="inline-message error request-error" role="alert"><AlertCircle :size="16" /><pre>{{ error }}</pre></div>
    <div v-if="notice" class="inline-message" role="status"><Check :size="16" />{{ notice }}</div>
    <div v-if="busy" class="request-pending" role="status"><LoaderCircle :size="17" class="spin" />正在请求重批接口，响应将在这里显示…</div>
    <section v-if="response !== null" class="judge-response" aria-label="重批接口响应">
      <header><h3>重批接口响应</h3><div class="response-actions"><button class="button secondary" @click="emit('render', { requestText: executedRequest, responseText, scanReqId: props.scanReqId })"><ImageIcon :size="14" />重批渲染</button><button class="text-button" @click="copyResponse"><Copy :size="14" />复制响应 JSON</button></div></header>
      <div class="response-json"><JsonTree :value="response" wrap /></div>
    </section>
  </section>
</template>

<style scoped>
.judge-request { border-color: #c6cfe5; }
.request-heading, .judge-response header { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 16px; }
.request-heading h2 { font-size: 17px; }.request-heading p { margin-top: 6px; color: #7b8494; font: 12px/1.7 Consolas, 'Microsoft YaHei', monospace; }
.request-controls { display: flex; align-items: center; flex-wrap: wrap; gap: 12px; }.request-controls .field { flex: 1; min-width: 240px; }.request-controls small { font: 11px/1.6 Consolas, monospace; }
.request-body { margin: 14px 0; }.request-body header { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 8px; color: #4a5e81; font-size: 13px; }.request-body textarea { font: 13px/1.8 Consolas, 'Microsoft YaHei', monospace; min-height: 105px; }.response-actions { display: flex; align-items: center; flex-wrap: wrap; gap: 12px; }
.request-error { align-items: flex-start; }.request-error pre { margin: 0; max-height: 320px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; font: 12px/1.8 Consolas, monospace; }.request-error svg { flex-shrink: 0; }
.request-pending { display: flex; align-items: center; gap: 9px; padding: 24px 0; font-size: 13px; color: #747e91; }
.judge-response { margin-top: 18px; }.judge-response h3 { font-size: 14px; }.judge-response header { margin-bottom: 10px; }.response-json { max-height: 560px; overflow: auto; border: 1px solid #e1e5ed; border-radius: 5px; }
</style>
