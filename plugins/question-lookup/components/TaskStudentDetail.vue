<script setup lang="ts">
import SearchBox from '../../sdk/components/SearchBox.vue'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { AlertCircle, ArrowLeft, Braces, ChevronRight, FileText, LoaderCircle, RefreshCw, Search, X } from '@lucide/vue'
import type { QueryEnvironment } from '../../../src/shared/types'
import type { TaskInfo, TaskStudent } from '../task-data'
import { desktop, unwrap } from '../../sdk/desktop'
import { environmentLabel } from '../query-environment'
import { filterQuestions, flattenQuestions, studentStudyReport, taskResources } from '../task-study-report'
import type { StudentQuestion, StudentStudyReport, TaskResource } from '../task-study-report'
import TaskJsonPreview from './TaskJsonPreview.vue'

const props = withDefaults(defineProps<{ info: TaskInfo; student: TaskStudent; className: string; environment: QueryEnvironment; active?: boolean }>(), { active: true })
const emit = defineEmits<{ back: []; loading: [value: boolean] }>()
interface ResourceState { resource: TaskResource; report: StudentStudyReport | null; error: string; loading: boolean }
const resources = ref<ResourceState[]>([]), loading = ref(false), error = ref(''), filter = ref('')
const selectedKey = ref(''), showDefinition = ref(false), showReport = ref(false)
let revision = 0
const totalQuestions = computed(() => resources.value.reduce((sum, item) => sum + (item.report?.questions.length ?? 0), 0))
const totalChildren = computed(() => resources.value.reduce((sum, item) => sum + flattenQuestions(item.report?.questions ?? []).filter(question => question.label.includes('-')).length, 0))
const visibleResources = computed(() => resources.value.map(item => ({ ...item, visible: filterQuestions(item.report?.questions ?? [], filter.value) })))
const matchCount = computed(() => visibleResources.value.reduce((sum, item) => sum + flattenQuestions(item.visible).filter(question => question.id.includes(filter.value.trim())).length, 0))
const entries = computed(() => resources.value.flatMap(item => flattenQuestions(item.report?.questions ?? []).map(question => ({ key: `${item.resource.key}:${question.key}`, question, item }))))
const selected = computed(() => entries.value.find(item => item.key === selectedKey.value))
const selectedResource = computed(() => resources.value.find(item => selectedKey.value === item.resource.key) ?? selected.value?.item)
const reportRaw = computed(() => selectedResource.value?.report?.raw)
const failedCount = computed(() => resources.value.filter(item => !!item.error).length)
const initialEmpty = computed(() => !resources.value.some(item => item.resource.questionResource))
watch(loading, value => emit('loading', value), { immediate: true, flush: 'sync' })
watch(selectedKey, () => { showDefinition.value = false; showReport.value = false })
watch([visibleResources, filter], () => {
  const visible = visibleResources.value.flatMap(item => flattenQuestions(item.visible).map(question => `${item.resource.key}:${question.key}`))
  if (filter.value.trim()) {
    const matches = entries.value.filter(item => visible.includes(item.key) && item.question.id.includes(filter.value.trim()))
    if (!matches.some(item => item.key === selectedKey.value)) selectedKey.value = matches[0]?.key ?? ''
  } else if (!selectedKey.value) selectedKey.value = visible[0] ?? ''
}, { flush: 'sync' })

function select(resource: TaskResource, question: StudentQuestion): void { selectedKey.value = `${resource.key}:${question.key}` }
async function loadResource(item: ResourceState, ticket: number): Promise<void> {
  item.loading = true; item.error = ''
  try {
    const result = unwrap(await desktop.taskStudyReport(props.info.id, props.student.id, item.resource.id, props.environment))
    if (ticket !== revision) return
    item.report = studentStudyReport(result)
  } catch (reason) { if (ticket === revision) item.error = (reason as Error).message }
  finally { if (ticket === revision) item.loading = false }
}
async function load(): Promise<void> {
  const ticket = ++revision
  loading.value = true; error.value = ''; resources.value = []; selectedKey.value = ''
  try {
    const result = unwrap(await desktop.taskResources(props.info.id, props.student.id, props.environment))
    if (ticket !== revision) return
    resources.value = taskResources(result).map(resource => ({ resource, report: null, error: '', loading: resource.questionResource }))
    const queue = resources.value.filter(item => item.resource.questionResource)
    // 任务可能包含多个题目资源，全部读取；限制并发，单个失败不阻塞其他资源。
    let next = 0
    await Promise.all(Array.from({ length: Math.min(3, queue.length) }, async () => {
      while (next < queue.length && ticket === revision) { const item = queue[next++]; await loadResource(item, ticket) }
    }))
  } catch (reason) { if (ticket === revision) error.value = (reason as Error).message }
  finally { if (ticket === revision) loading.value = false }
}
async function retry(item: ResourceState): Promise<void> {
  if (loading.value) return
  loading.value = true
  const ticket = revision
  try {
    await loadResource(item, ticket)
    if (ticket === revision && selectedKey.value === item.resource.key && item.report?.questions.length) select(item.resource, item.report.questions[0])
  }
  finally { if (ticket === revision) loading.value = false }
}
onMounted(() => { void load() })
onUnmounted(() => { revision++; emit('loading', false) })
</script>

<template>
  <section class="student-detail" aria-label="学生作答详情">
    <header class="detail-heading"><div><button class="text-button" @click="emit('back')"><ArrowLeft :size="15" />返回学生列表</button><h2>{{ student.name }}<span>学生作答详情</span></h2><p>{{ className }} · 学生 ID {{ student.id }} · {{ environmentLabel(environment) }}</p></div><button class="button secondary" :disabled="loading" @click="load"><LoaderCircle v-if="loading" :size="14" class="spin" /><RefreshCw v-else :size="14" />重新查询</button></header>
    <div class="detail-summary"><span>{{ info.name || '未命名任务' }}</span><span>{{ resources.length }} 个资源</span><span>{{ totalQuestions }} 道大题 · {{ totalChildren }} 道小题</span><span v-if="loading" role="status">正在加载所有资源…</span><span v-if="failedCount" class="failure">{{ failedCount }} 个资源查询失败</span></div>
    <div v-if="error" class="inline-message error detail-error" role="alert"><AlertCircle :size="16" /><pre>{{ error }}</pre></div>
    <div v-if="!error && !resources.length && loading" class="detail-empty"><LoaderCircle :size="20" class="spin" />正在查询学生的任务资源…</div>
    <div v-else-if="!error && !resources.length" class="detail-empty">该学生的任务未返回资源。</div>
    <div v-else-if="resources.length" class="answer-layout card">
      <aside class="question-directory" aria-label="题目目录">
        <SearchBox class="question-search"><input v-model="filter" aria-label="搜索题目 ID" placeholder="搜索大题 / 小题 ID" spellcheck="false" /><button v-if="filter" aria-label="清空题目 ID 筛选" @click="filter = ''"><X :size="14" /></button></SearchBox>
        <p v-if="filter.trim()" class="search-count" role="status">匹配 {{ matchCount }} 道题<template v-if="loading"> · 查询中</template></p>
        <div class="directory-scroll">
          <section v-for="item in visibleResources" :key="item.resource.key" class="resource-group" :aria-label="item.resource.name">
            <div class="resource-name"><FileText :size="14" /><span>{{ item.resource.name }}</span><small>{{ item.report?.questions.length ?? 0 }}</small></div>
            <p v-if="item.loading" class="resource-message"><LoaderCircle :size="13" class="spin" />查询中…</p>
            <div v-else-if="item.error" class="resource-failed"><span>此资源查询失败</span><button class="text-button" @click="selectedKey = item.resource.key">查看错误</button></div>
            <p v-else-if="!item.resource.questionResource" class="resource-message">资料资源，无题目作答</p>
            <p v-else-if="!item.visible.length" class="resource-message">{{ filter.trim() ? '无匹配题目' : '暂无题目' }}</p>
            <button v-for="question in flattenQuestions(item.visible)" :key="question.key" class="question-entry" :class="{ child: question.label.includes('-'), selected: selectedKey === `${item.resource.key}:${question.key}` }" :aria-current="selectedKey === `${item.resource.key}:${question.key}` ? 'true' : undefined" :aria-label="`第 ${question.label} 题 ${question.id}`" @click="select(item.resource, question)"><span class="question-line"><b>{{ question.label }}</b><span class="question-status badge" :class="{ correct: question.status === '全对', wrong: question.status === '错误', pending: ['半对', '待批改'].includes(question.status) }">{{ question.status }}</span></span><span class="question-id">{{ question.id || '未返回题目 ID' }}</span></button>
          </section>
        </div>
      </aside>
      <main class="answer-content" aria-label="当前题目作答">
        <template v-if="selected">
          <div class="answer-heading"><div><p class="answer-breadcrumb">{{ selected.item.resource.name }}<ChevronRight :size="12" />第 {{ selected.question.label }} 题</p><h3>{{ selected.question.label.includes('-') ? '小题' : '题目' }} {{ selected.question.id || '--' }}</h3></div><span class="badge badge-accent">{{ selected.question.status }}</span></div>
          <div v-if="selected.question.raw" class="answer-facts"><span v-if="selected.question.raw.score != null">得分 {{ selected.question.raw.score }}<template v-if="selected.question.raw.set_total_score != null"> / {{ selected.question.raw.set_total_score }}</template></span><span v-if="Number(selected.question.raw.redo_pending) === 1" class="pending">待重做</span></div>
          <TaskJsonPreview v-if="selected.question.raw" :key="selected.key" :value="selected.question.raw" title="学生作答完整 JSON" :active="active" />
          <div v-else class="detail-empty missing-answer">接口未返回该小题的作答记录。题目保留在目录中，可查看下方题目信息。</div>
          <div class="extra-actions"><button v-if="selected.question.definition" class="text-button" :aria-expanded="showDefinition" @click="showDefinition = !showDefinition"><Braces :size="14" />{{ showDefinition ? '收起题目信息' : '题目信息 JSON' }}</button><button class="text-button" :aria-expanded="showReport" @click="showReport = !showReport"><Braces :size="14" />{{ showReport ? '收起资源报告' : '资源完整报告 JSON' }}</button></div>
          <TaskJsonPreview v-if="showDefinition" :value="selected.question.definition" title="题目信息 JSON" :active="active" />
          <TaskJsonPreview v-if="showReport" :value="reportRaw" title="资源完整报告 JSON" :active="active" />
        </template>
        <template v-else-if="selectedResource?.error"><div class="resource-error-heading"><h3>{{ selectedResource.resource.name }}</h3><button class="button secondary" :disabled="loading" @click="retry(selectedResource)"><RefreshCw :size="14" />重试此资源</button></div><div class="inline-message error detail-error" role="alert"><AlertCircle :size="16" /><pre>{{ selectedResource.error }}</pre></div></template>
        <div v-else class="detail-empty"><Search :size="24" /><p>{{ filter.trim() ? '没有匹配的题目 ID，请修改筛选条件。' : loading ? '正在加载题目作答…' : initialEmpty ? '当前任务仅包含资料资源。' : '请从左侧选择题目或小题查看作答。' }}</p></div>
      </main>
    </div>
  </section>
</template>

<style scoped>
.detail-heading { display: flex; justify-content: space-between; align-items: center; gap: 16px; margin: 8px 0 16px; }
.detail-heading h2 { margin-top: 14px; font-size: 21px; font-weight: 600; color: var(--text-primary); }
.detail-heading h2 span { margin-left: 12px; font-size: 14px; color: var(--text-muted); }
.detail-heading p { margin-top: 7px; color: var(--text-muted); font-size: 12px; overflow-wrap: anywhere; }
.detail-summary { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 22px; margin-bottom: 20px; color: var(--text-muted); font-size: 12px; }
.detail-summary > :first-child { color: var(--text-secondary); }
.failure { color: var(--rose); }
.answer-layout { display: grid; grid-template-columns: 254px minmax(0, 1fr); min-height: 500px; overflow: hidden; }
.question-directory { background: var(--bg-subtle); border-right: 1px solid var(--border); padding: 16px 10px; min-width: 0; }
.search-count { padding: 0 8px 10px; font-size: 11px; color: var(--text-muted); }
.directory-scroll { max-height: 70vh; overflow: auto; }
.resource-group { margin-bottom: 18px; }
.resource-name { display: flex; align-items: center; gap: 6px; color: var(--text-muted); font-size: 12px; padding: 7px 8px; }
.resource-name > span { min-width: 0; flex: 1; overflow-wrap: anywhere; }
.resource-name > svg { flex-shrink: 0; }
.resource-name small { color: var(--text-muted); }
.resource-message, .resource-failed { padding: 10px 8px; font-size: 12px; color: var(--text-muted); display: flex; gap: 5px; align-items: center; flex-wrap: wrap; }
.resource-failed { color: var(--rose); }
.question-entry { display: block; width: 100%; margin: 3px 0; padding: 10px 12px; border-radius: 9px; text-align: left; border-left: 2px solid transparent; }
.question-entry:hover { background: var(--bg-muted); }
.question-entry.selected { background: var(--accent-soft); border-left-color: var(--accent); }
.question-entry.child { padding-left: 26px; }
.question-line { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.question-line b { color: var(--text-secondary); font-weight: 600; font-size: 13px; }
.question-id { display: block; margin-top: 5px; color: var(--text-muted); font: 11px/1.5 var(--font-mono); overflow-wrap: anywhere; }
.question-entry.selected .question-id, .question-entry.selected b { color: var(--accent-hover); }
.question-status { font-size: 10px; color: var(--text-muted); }
.question-status.correct { color: var(--emerald); }
.question-status.wrong { color: var(--rose); }
.question-status.pending, .pending { color: var(--amber); }
.answer-content { min-width: 0; padding: 22px; }
.answer-heading { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 12px; }
.answer-breadcrumb { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; color: var(--text-muted); font-size: 11px; margin-bottom: 10px; }
.answer-heading h3 { font-size: 16px; font-weight: 600; color: var(--text-primary); overflow-wrap: anywhere; }
.answer-facts { display: flex; flex-wrap: wrap; gap: 14px; color: var(--text-muted); font-size: 11px; margin: 8px 0 16px; }
.extra-actions { display: flex; flex-wrap: wrap; gap: 16px; margin: 14px 0; }
.extra-actions ~ .task-json { margin-top: 14px; }
.detail-empty { padding: 60px 20px; display: flex; align-items: center; justify-content: center; flex-direction: column; gap: 14px; color: var(--text-muted); font-size: 13px; line-height: 1.8; text-align: center; }
.missing-answer { padding: 32px 20px; border: 1px dashed var(--border); border-radius: 9px; }
.resource-error-heading { display: flex; align-items: center; justify-content: space-between; gap: 14px; margin-bottom: 16px; }
.resource-error-heading h3 { font-size: 15px; color: var(--text-primary); }
@media (max-width: 1000px) { .answer-layout { grid-template-columns: 216px minmax(0, 1fr); }
.answer-content { padding: 16px; } }
@media (max-width: 720px) { .answer-layout { grid-template-columns: minmax(0,1fr); }
.directory-scroll { max-height: 220px; }
.question-directory { border-right: 0; border-bottom: 1px solid var(--border); }
.detail-heading { align-items: flex-start; }
.detail-heading h2 span { display: block; margin: 5px 0 0; } }

.question-search { margin: 0 4px 12px; }
.question-status.correct { background: var(--emerald-soft); }
.question-status.wrong { background: var(--rose-soft); }
.question-status.pending { background: var(--amber-soft); }
.detail-heading, .answer-heading, .resource-error-heading { flex-wrap: wrap; overflow-wrap: anywhere; }
</style>
