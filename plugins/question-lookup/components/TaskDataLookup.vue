<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { AlertCircle, ArrowDownUp, LoaderCircle, Search, Users } from '@lucide/vue'
import { desktop, unwrap } from '../../sdk/desktop'
import { environmentLabel, queryEnvironment } from '../query-environment'
import { taskInfo, taskStudents } from '../task-data'
import type { TaskInfo, TaskStudent } from '../task-data'
import StudentApiSettings from './StudentApiSettings.vue'
import TaskSummary from './TaskSummary.vue'
import TaskStudentDetail from './TaskStudentDetail.vue'

withDefaults(defineProps<{ active?: boolean }>(), { active: true })
const emit = defineEmits<{ saving: [value: boolean] }>()
const taskId = ref(''), studentName = ref(''), selectedClassKey = ref('')
const info = ref<TaskInfo | null>(null), students = ref<TaskStudent[]>([])
const total = ref(0), queried = ref(false), searchedName = ref('')
const busy = ref<'task' | 'students' | ''>(''), error = ref('')
const configured = ref(false), credentialsLoading = ref(true), saving = ref(false)
const selectedStudent = ref<TaskStudent | null>(null), detailLoading = ref(false)
let revision = 0
const currentClass = computed(() => info.value?.classes.find(item => item.key === selectedClassKey.value))
const canQuery = computed(() => /^\d{1,20}$/.test(taskId.value.trim()) && configured.value && !credentialsLoading.value && !saving.value && !busy.value)
const hasGroups = computed(() => students.value.some(student => !!student.group))
const sort = ref<{ key: 'scoreRate' | 'submitTimestamp' | 'grading'; descending: boolean }>({ key: 'scoreRate', descending: true })
const sortedStudents = computed(() => [...students.value].sort((a, b) => {
  const left = a[sort.value.key] ?? -1, right = b[sort.value.key] ?? -1
  const comparison = typeof left === 'string' ? left.localeCompare(String(right), 'zh-CN') : Number(left) - Number(right)
  return sort.value.descending ? -comparison : comparison
}))
function changeSort(key: typeof sort.value.key): void { sort.value = { key, descending: sort.value.key === key ? !sort.value.descending : true } }
function ariaSort(key: typeof sort.value.key): 'ascending' | 'descending' | 'none' {
  return sort.value.key === key ? sort.value.descending ? 'descending' : 'ascending' : 'none'
}
function clearStudents(): void { selectedStudent.value = null; detailLoading.value = false; students.value = []; total.value = 0; queried.value = false; searchedName.value = '' }
function reset(): void { revision++; busy.value = ''; error.value = ''; info.value = null; selectedClassKey.value = ''; clearStudents() }
watch([queryEnvironment, taskId], reset, { flush: 'sync' })

async function loadStudents(ticket: number): Promise<void> {
  const classInfo = currentClass.value, base = info.value
  if (!base || !classInfo) return
  const name = studentName.value.trim(), environment = queryEnvironment.value
  const result = unwrap(await desktop.taskGradeDetail(base.id, classInfo.id, classInfo.classType, name, environment))
  if (ticket !== revision) return
  const parsed = taskStudents(result)
  students.value = parsed.students; total.value = parsed.total; queried.value = true; searchedName.value = name
}
async function queryTask(): Promise<void> {
  if (!canQuery.value) return
  const ticket = ++revision, id = taskId.value.trim(), environment = queryEnvironment.value
  busy.value = 'task'; error.value = ''; info.value = null; selectedClassKey.value = ''; clearStudents()
  try {
    const result = unwrap(await desktop.taskBaseInfo(id, environment))
    if (ticket !== revision) return
    info.value = taskInfo(result, id)
    selectedClassKey.value = info.value.classes[0]?.key ?? ''
    if (currentClass.value) await loadStudents(ticket)
  } catch (reason) { if (ticket === revision) error.value = (reason as Error).message }
  finally { if (ticket === revision) busy.value = '' }
}
async function queryStudents(): Promise<void> {
  if (!currentClass.value || busy.value || saving.value || !configured.value || credentialsLoading.value) return
  const ticket = ++revision
  busy.value = 'students'; error.value = ''; clearStudents()
  try { await loadStudents(ticket) }
  catch (reason) { if (ticket === revision) error.value = (reason as Error).message }
  finally { if (ticket === revision) busy.value = '' }
}
async function search(): Promise<void> { if (info.value && currentClass.value) await queryStudents(); else await queryTask() }
function openStudent(student: TaskStudent): void {
  if (!busy.value && !saving.value && !credentialsLoading.value && /^\d{1,20}$/.test(student.id)) selectedStudent.value = student
}
onUnmounted(() => { revision++ })
</script>

<template>
  <div class="task-lookup">
    <StudentApiSettings :busy="!!busy || detailLoading" @configured="configured = $event" @loading="credentialsLoading = $event" @saving="saving = $event; emit('saving', $event)" />
    <TaskStudentDetail v-if="selectedStudent && info && currentClass" :key="`${queryEnvironment}:${info.id}:${selectedStudent.id}`" :info="info" :student="selectedStudent" :class-name="currentClass.name" :environment="queryEnvironment" :active="active" @back="selectedStudent = null" @loading="detailLoading = $event" />
    <div v-show="!selectedStudent">
    <form class="settings-card task-query-form" aria-label="任务查询条件" @submit.prevent="search">
      <div class="section-title"><div><h2>查询条件</h2><p>填写任务 ID，自动获取班级并查询学生列表。</p></div><span class="pill">只读查询</span></div>
      <div class="task-filters">
        <label class="field"><span>task_id <b>*</b></span><input v-model="taskId" inputmode="numeric" placeholder="例如 4145898830494307" required pattern="\s*[0-9]{1,20}\s*" maxlength="24" /></label>
        <label class="field"><span>班级</span><select v-model="selectedClassKey" aria-label="班级" :disabled="!info?.classes.length || !!busy || saving" @change="queryStudents"><option v-if="!info?.classes.length" value="">查询任务后自动获取</option><option v-for="item in info?.classes" :key="item.key" :value="item.key">{{ item.name }}</option></select></label>
        <label class="field"><span>学生姓名</span><input v-model="studentName" :disabled="!!busy" placeholder="支持姓名筛选，留空查询全部" maxlength="100" /></label>
      </div>
      <div class="form-actions"><button type="button" class="button primary" :disabled="!canQuery" @click="queryTask"><LoaderCircle v-if="busy === 'task'" :size="15" class="spin" /><Search v-else :size="15" />{{ busy === 'task' ? '正在查询…' : '查询任务' }}</button><button type="submit" class="button secondary" :disabled="!canQuery || !currentClass"><LoaderCircle v-if="busy === 'students'" :size="15" class="spin" /><Search v-else :size="15" />筛选学生</button></div>
    </form>
    <div v-if="error" class="inline-message error task-error" role="alert"><AlertCircle :size="16" /><pre>{{ error }}</pre></div>
    <TaskSummary v-if="info" :key="info.id" :info="info" :active="active && !selectedStudent" />
    <section v-if="info" class="settings-card task-results" aria-label="任务学生列表" :aria-busy="!!busy">
      <div class="section-title"><div><h2>{{ info.name || '任务学生列表' }}</h2><p>{{ environmentLabel(queryEnvironment) }} · 任务 ID {{ info.id }}<template v-if="currentClass"> · {{ currentClass.name }}</template></p></div><span class="student-count"><Users :size="16" />共 {{ total }} 人</span></div>
      <p v-if="searchedName" class="filter-summary">姓名筛选：{{ searchedName }}</p>
      <div v-if="!info.classes.length" class="task-empty">该任务未返回可查询的班级。</div>
      <div v-else-if="busy" class="task-empty" role="status"><LoaderCircle :size="18" class="spin" />正在加载学生列表…</div>
      <div v-else-if="queried" class="student-table-wrap">
        <table class="student-table"><thead><tr><th class="index-cell">序号</th><th class="name-cell">学生</th><th class="student-id-cell">学生 ID</th><th v-if="hasGroups">所属小组</th><th>完成状态</th><th :aria-sort="ariaSort('submitTimestamp')"><button @click="changeSort('submitTimestamp')">提交时间<ArrowDownUp :size="13" /></button></th><th :aria-sort="ariaSort('scoreRate')"><button @click="changeSort('scoreRate')">得分率<ArrowDownUp :size="13" /></button></th><th :aria-sort="ariaSort('grading')"><button @click="changeSort('grading')">批改状态<ArrowDownUp :size="13" /></button></th></tr></thead>
          <tbody><tr v-for="(student, index) in sortedStudents" :key="`${student.id}:${index}`" class="student-row" @click="openStudent(student)"><td class="index-cell">{{ index + 1 }}</td><td class="name-cell"><button class="student-link" :disabled="saving || credentialsLoading || !/^\d{1,20}$/.test(student.id)" :aria-label="`查看 ${student.name} 的作答详情`" @click.stop="openStudent(student)">{{ student.name }}</button></td><td class="student-id-cell">{{ /^\d{1,20}$/.test(student.id) ? student.id : '--' }}</td><td v-if="hasGroups">{{ student.group || '--' }}</td><td><span class="completion" :class="{ complete: student.completed }">{{ student.completed ? '已完成' : '未完成' }}</span></td><td class="time-cell" :class="{ muted: !student.submitTimestamp }">{{ student.submitTime }}</td><td class="rate-cell" :class="{ muted: student.scoreRate == null, high: student.scoreRate != null && student.scoreRate >= 80, low: student.scoreRate != null && student.scoreRate < 60 }">{{ student.scoreRate == null ? '--' : `${student.scoreRate}%` }}</td><td :class="{ pending: student.grading === '未批完', muted: student.grading === '--' }">{{ student.grading }}</td></tr><tr v-if="!students.length"><td :colspan="hasGroups ? 8 : 7" class="task-empty">{{ searchedName ? '没有找到符合姓名条件的学生。' : '暂无学生数据。' }}</td></tr></tbody>
        </table>
      </div>
    </section>
    <div v-else-if="!busy && !error" class="task-welcome"><Users :size="26" /><p>输入任务 ID，查看各班学生的完成与批改情况。</p></div>
    </div>
  </div>
</template>

<style scoped>
.task-filters { display: grid; grid-template-columns: minmax(200px, 1.1fr) minmax(180px, 1fr) minmax(180px, 1fr); gap: 18px; }
.field select { width: 100%; height: 40px; padding: 8px 12px; border: 1px solid #dcdfe7; border-radius: 6px; color: #383d4b; background: white; font: inherit; }
.field select:disabled { background: #f6f7fa; color: #8b909c; }
.student-count { display: inline-flex; align-items: center; gap: 7px; color: #616b85; white-space: nowrap; font-size: 13px; }
.task-results { overflow: hidden; }
.task-results .section-title h2 { overflow-wrap: anywhere; }
.filter-summary { margin: -3px 0 14px; color: #68708a; font-size: 13px; }
.student-table-wrap { overflow: auto; max-height: 64vh; border: 1px solid #e4e7ee; border-radius: 7px; }
.student-table { width: 100%; min-width: 920px; border-collapse: collapse; text-align: center; font-size: 13px; }
.student-table th { position: sticky; top: 0; z-index: 1; height: 43px; padding: 10px 15px; background: #f5f6fa; color: #656d80; font-weight: 500; white-space: nowrap; border-bottom: 1px solid #e4e7ee; }
.student-table th button { display: inline-flex; align-items: center; justify-content: center; gap: 7px; color: inherit; }
.student-table th[aria-sort=descending], .student-table th[aria-sort=ascending] { color: #4758c8; }
.student-table td { padding: 14px 15px; border-bottom: 1px solid #edf0f5; color: #3d4657; }
.student-table tr:last-child td { border-bottom: 0; }
.student-table tbody tr:hover { background: #f9faff; }
.student-table .index-cell { width: 64px; color: #9399a8; }
.student-table .name-cell { text-align: left; min-width: 120px; }
.student-table .student-id-cell { min-width: 160px; white-space: nowrap; font-variant-numeric: tabular-nums; user-select: text; }
.student-table td.name-cell { color: #455cc4; font-weight: 500; }
.student-row { cursor: pointer; }.student-link { color: #455cc4; text-align: left; }.student-link:hover { text-decoration: underline; }.student-link:disabled { color: #a0a8b8; }
.time-cell { white-space: nowrap; font-variant-numeric: tabular-nums; }
.completion { display: inline-flex; align-items: center; gap: 6px; color: #8b94a6; white-space: nowrap; }
.completion:before { content: ''; width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
.completion.complete, .student-table .high { color: #248568; }
.student-table .low { color: #bd554b; }
.student-table .rate-cell { font-variant-numeric: tabular-nums; }
.student-table .muted { color: #9ca3b1; }
.student-table .pending { color: #af751d; }
.task-empty, .task-welcome { padding: 40px 20px !important; text-align: center; color: #949baa !important; font-size: 13px; }
.task-empty > svg { vertical-align: middle; margin-right: 6px; }
.task-welcome { display: grid; justify-items: center; gap: 12px; padding: 65px 20px !important; }
.task-error { align-items: flex-start; }
.task-error > svg { flex-shrink: 0; margin-top: 4px; }
.task-error pre { margin: 0; max-height: 420px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; font: 12px/1.8 Consolas, 'Microsoft YaHei', monospace; }
@media (max-width: 900px) { .task-filters { grid-template-columns: 1fr 1fr; }.task-filters > :last-child { grid-column: 1 / -1; } }
@media (max-width: 560px) { .task-filters { grid-template-columns: 1fr; } }
</style>
