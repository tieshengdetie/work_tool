<script setup lang="ts">
import { submitInSandbox } from '../../sdk/submit'
import { ref, watch } from 'vue'
import type { DesktopAPI, QuestionEndpoints, QueryEnvironment } from '../../../src/shared/types'

const props = defineProps<{
  environment: QueryEnvironment
  api: Pick<DesktopAPI, 'questionEndpointSettings' | 'saveQuestionEndpoints'>
}>()
const emit = defineEmits<{ busy: [value: boolean] }>()
const fields = [
  { key: 'question', label: '题目数据查询', method: 'POST' },
  { key: 'studentImage', label: '学生作答图', method: 'GET' },
  { key: 'taskBaseInfo', label: '任务基础信息', method: 'GET' },
  { key: 'taskGradeDetail', label: '任务学生列表', method: 'GET' },
  { key: 'taskResources', label: '学生作答资源', method: 'GET' },
  { key: 'taskStudyReport', label: '作答报告', method: 'GET' },
  { key: 'machineJudge', label: '重新批改', method: 'POST' },
  { key: 'authOrigin', label: '认证请求 Origin', method: '' },
] as const
const form = ref<QuestionEndpoints>()
const defaults = ref<QuestionEndpoints>()
const loading = ref(false)
const saving = ref(false)
const error = ref('')
const notice = ref('')
let revision = 0

async function load() {
  const current = ++revision
  form.value = undefined
  loading.value = true
  error.value = ''; notice.value = ''
  const result = await props.api.questionEndpointSettings(props.environment)
  if (current !== revision) return
  loading.value = false
  if (result.ok) {
    form.value = result.data.current
    defaults.value = result.data.defaults
  } else error.value = result.error
}

async function save() {
  if (!form.value || saving.value) return
  const current = revision
  saving.value = true
  emit('busy', true)
  error.value = ''; notice.value = ''
  try {
    const result = await props.api.saveQuestionEndpoints(props.environment, { ...form.value })
    if (current !== revision) return
    if (result.ok) notice.value = '当前环境的接口地址已保存'
    else error.value = result.error
  } finally {
    saving.value = false
    emit('busy', false)
  }
}

function restoreDefaults() {
  if (!defaults.value) return
  form.value = { ...defaults.value }
  error.value = ''
  notice.value = '已填入默认地址，点击「保存接口地址」生效。'
}
watch(() => props.environment, load, { immediate: true })
</script>

<template>
  <section class="settings-card endpoint-settings" :class="{ production: environment === 'production' }" aria-label="接口地址设置">
    <div class="section-title">
      <div><h2>{{ environment === 'production' ? '正式环境' : '测试环境' }}接口地址</h2>
      <p>留空使用默认 URL。作答图和任务请求会向对应地址发送当前环境的认证信息。</p></div>
    </div>
    <p v-if="loading" role="status">正在读取接口地址…</p>
    <form v-else-if="form" class="form-grid endpoint-form" @submit.prevent="save">
      <label v-for="field in fields" :key="field.key" class="field">
        <span>{{ field.label }} <small v-if="field.method" class="badge badge-indigo">{{ field.method }}</small></span>
        <input v-model="form[field.key]" type="url" :placeholder="defaults?.[field.key]" :disabled="saving" maxlength="2048" autocomplete="off" spellcheck="false" />
      </label>
      <div class="form-actions">
        <button type="button" class="button secondary" :disabled="saving" @click="restoreDefaults">恢复默认值</button>
        <button type="submit" @click="submitInSandbox" class="button primary" :disabled="saving">{{ saving ? '保存中…' : '保存接口地址' }}</button>
      </div>
    </form>
    <p v-if="error" class="inline-message error" role="alert">{{ error }} <button v-if="!form" type="button" class="text-button" @click="load">重试</button></p>
    <p v-if="notice" class="inline-message" role="status">{{ notice }}</p>
  </section>
</template>

<style scoped>
.endpoint-settings.production { border-color: var(--amber); }
.endpoint-form input { font: 12px var(--font-mono); }
.endpoint-form small { padding: 1px 6px; font: 10px var(--font-mono); }
.endpoint-form .form-actions { grid-column: 1 / -1; margin-top: 2px; justify-content: flex-end; }
@media (max-width: 920px) { .endpoint-form { grid-template-columns: minmax(0, 1fr); } }
</style>
