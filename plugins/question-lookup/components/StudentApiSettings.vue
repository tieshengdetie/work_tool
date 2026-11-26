<script setup lang="ts">
import { onUnmounted, ref, watch } from 'vue'
import { AlertCircle, Check, Clipboard, LoaderCircle, Save, Settings2 } from '@lucide/vue'
import { desktop, unwrap } from '../../sdk/desktop'
import { tokenIdentity } from '../student-images'
import { extractCurlCredentials } from '../curl-headers'
import { environmentLabel, queryEnvironment } from '../query-environment'
import { studentApiRevision } from '../student-api-profile'

const props = withDefaults(defineProps<{ busy?: boolean; help?: string }>(), { busy: false, help: '与学生作答图查询共用当前环境的接口认证信息。' })
const emit = defineEmits<{ configured: [value: boolean]; loading: [value: boolean]; saving: [value: boolean] }>()
const error = ref(''), notice = ref('')
const configured = ref(false)
const settingsOpen = ref(false)
const credentialsLoading = ref(true)
const saving = ref(false)
const credentialsForm = ref<HTMLFormElement | null>(null)
const token = ref('')
const userId = ref('')
const userType = ref('100')
const platform = ref('4')
const authMode = ref<'manual' | 'curl'>('manual')
const curlText = ref('')
const curlFeedback = ref('')
const curlValid = ref(false)
let profileRevision = 0
let credentialsTask: Promise<void> = Promise.resolve()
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
async function saveCredentials(event?: KeyboardEvent): Promise<void> {
  if (event && (event.isComposing || !(event.target instanceof HTMLInputElement))) return
  if (saving.value || credentialsLoading.value || props.busy) return
  if (authMode.value === 'curl' && !curlValid.value) {
    const parsed = extractCurlCredentials(curlText.value)
    if (!parsed.ok) curlFeedback.value = parsed.error
    return
  }
  if (!credentialsForm.value?.reportValidity()) return
  saving.value = true; error.value = ''; notice.value = ''
  emit('saving', true)
  try {
    unwrap(await desktop.saveStudentApi({ token: token.value, userId: userId.value, userType: userType.value, platform: platform.value }, queryEnvironment.value))
    configured.value = true; settingsOpen.value = false; token.value = ''
    curlText.value = ''; authMode.value = 'manual'
    studentApiRevision.value++
    notice.value = '接口认证信息已加密保存到本机，重新安装后仍会保留。'
  } catch (reason) { error.value = (reason as Error).message }
  finally { saving.value = false; emit('saving', false) }
}
async function loadCredentials(): Promise<void> {
  const revision = ++profileRevision
  credentialsLoading.value = true; configured.value = false; settingsOpen.value = false
  error.value = ''; notice.value = ''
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

watch(configured, value => emit('configured', value), { immediate: true, flush: 'sync' })
watch(credentialsLoading, value => emit('loading', value), { immediate: true, flush: 'sync' })
watch([queryEnvironment, studentApiRevision], () => { credentialsTask = loadCredentials() }, { immediate: true, flush: 'sync' })
onUnmounted(() => { profileRevision++; emit('saving', false) })
defineExpose({ ready: () => credentialsTask })
</script>

<template>
  <div class="api-authentication">
    <div class="student-heading"><p>{{ help }}</p><button class="text-button" :disabled="credentialsLoading" @click="settingsOpen = !settingsOpen"><Settings2 :size="15" />接口认证<span class="auth-status" :class="{ ready: configured }">{{ credentialsLoading ? '读取中' : configured ? '已配置' : '未配置' }}</span></button></div>
    <section v-if="settingsOpen" class="settings-card api-settings" aria-label="接口认证设置">
      <div class="section-title"><div><h2>{{ environmentLabel(queryEnvironment) }} · 接口认证</h2><p>两个环境的认证信息分别加密保存在当前电脑。过期后在这里更新。</p></div></div>
      <div class="auth-input-modes" role="group" aria-label="认证填写方式"><button type="button" :disabled="saving" :aria-pressed="authMode === 'manual'" :class="{ active: authMode === 'manual' }" @click="authMode = 'manual'">手动填写</button><button type="button" :disabled="saving" :aria-pressed="authMode === 'curl'" :class="{ active: authMode === 'curl' }" @click="authMode = 'curl'">粘贴 cURL</button></div>
      <form ref="credentialsForm" @submit.prevent @keydown.enter="saveCredentials">
        <div v-if="authMode === 'curl'" class="curl-import">
          <div class="curl-heading"><span>自动提取 token、user_id、user_type 和 platform</span><button type="button" class="text-button" :disabled="saving" @click="curlClipboard"><Clipboard :size="14" />从剪贴板粘贴 cURL</button></div>
          <label class="field"><span>cURL 请求</span><textarea v-model="curlText" :disabled="saving" class="request-text" rows="5" spellcheck="false" autocomplete="off" autocapitalize="off" maxlength="262144" placeholder="粘贴从浏览器复制的 cURL 请求，支持 Bash、CMD 和 PowerShell 格式" /></label>
          <p v-if="curlFeedback" class="curl-feedback" :class="{ valid: curlValid }" role="status">{{ curlFeedback }}</p>
        </div>
        <label class="field"><span>接口令牌</span><input v-model="token" type="password" autocomplete="new-password" spellcheck="false" :placeholder="configured ? '已保存；留空保留原令牌' : '粘贴接口请求中的 token'" /><small>{{ authMode === 'curl' ? '以下字段来自 cURL 请求头，可修改后保存。' : '粘贴令牌后会自动识别用户编号和用户类型，也可以手动填写。' }}</small></label>
        <div class="form-grid credential-fields api-credential-fields"><label class="field"><span>用户编号</span><input v-model="userId" inputmode="numeric" placeholder="请求头中的 user_id" required /></label><label class="field"><span>用户类型</span><input v-model="userType" inputmode="numeric" placeholder="请求头中的 user_type" required /></label><label class="field"><span>platform <b>*</b></span><input v-model.trim="platform" :disabled="saving" inputmode="numeric" placeholder="请求头中的 platform，默认 4" required pattern="[0-9]{1,10}" maxlength="10" title="platform 必须是 1～10 位数字" /><small>按当前环境保存，接口请求使用已保存的值。</small></label></div>
        <div class="form-actions"><button type="button" class="button primary" :disabled="saving || credentialsLoading || busy || (authMode === 'curl' && !curlValid)" @click="saveCredentials()"><LoaderCircle v-if="saving" :size="15" class="spin" /><Save v-else :size="15" />保存认证信息</button></div>
      </form>
    </section>
    <div v-if="error" class="inline-message error api-error" role="alert"><AlertCircle :size="16" /><pre>{{ error }}</pre></div>
    <div v-if="notice" class="inline-message" role="status"><Check :size="16" />{{ notice }}</div>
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
.form-actions { flex-wrap: wrap; }
</style>
