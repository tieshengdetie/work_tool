export interface TaskClass { key: string; id: string; name: string; classType: number }
export interface TaskInfo {
  id: string; name: string; classes: TaskClass[]; raw: Record<string, unknown>
  details: { label: string; value: string }[]; retrainEnabled: boolean
}
export interface TaskStudent {
  id: string; name: string; group: string; completed: boolean; submitted: boolean
  submitTime: string; submitTimestamp: number; scoreRate: number | null; grading: string
}
function object(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {}
}
function data(value: unknown): Record<string, unknown> { const root = object(value); return object(root.data ?? root) }
function text(value: unknown): string { return typeof value === 'string' || typeof value === 'number' ? String(value) : '' }
function number(value: unknown): number | null {
  if (value == null || value === '') return null
  const parsed = Number(value); return Number.isFinite(parsed) ? parsed : null
}

export function taskInfo(value: unknown, taskId: string): TaskInfo {
  const root = data(value), info = object(root.task_info ?? root)
  const classes = Array.isArray(info.class_info) ? info.class_info : []
  const seen = new Set<string>()
  const retrain = object(info.retrain_info ?? info.wrong_question_task)
  const retrainEnabled = info.has_retrain != null ? info.has_retrain === true || number(info.has_retrain) === 1
    : (number(retrain.id) ?? 0) > 0 || submitDate(retrain.retrain_time).timestamp > 0
  const retrainReturned = 'has_retrain' in info || 'retrain_info' in info || 'wrong_question_task' in info
  const lookup = (value: unknown, labels: Record<number, string>): string => labels[Number(value)] ?? (value == null ? '未返回' : String(value))
  const details = [
    { label: '发布时间', value: submitDate(info.release_time).display },
    { label: '截止时间', value: submitDate(info.deadline).display },
    { label: '任务类型', value: lookup(info.task_type, { 1: '课程任务', 2: '习题任务', 3: '举一反三', 4: '试卷任务', 5: '资料任务', 6: '游戏任务' }) },
    { label: '批改方式', value: lookup(info.correct_type, { 1: '粗批', 2: '打分' }) },
    { label: '错题重练', value: retrainEnabled ? '已开启' : retrainReturned ? '未开启' : '未返回' },
    ...(retrainEnabled ? [
      { label: '重练时间', value: submitDate(retrain.retrain_time).display },
      { label: '重练范围', value: lookup(retrain.question_type, { 0: '全部题型', 1: '主观题', 2: '客观题' }) },
      { label: '推送方式', value: lookup(retrain.push_method, { 1: '个性错题', 2: '共性错题' }) }
    ] : []),
    ...(info.teacher_name != null ? [{ label: '发布人', value: text(info.teacher_name) || '--' }] : []),
    ...(info.total_question != null ? [{ label: '题目总数', value: text(info.total_question) }] : []),
    ...(info.answer_publish_type != null ? [{ label: '答案公布', value: lookup(info.answer_publish_type, { 1: '提交后可见', 2: '定时公布', 3: '手动公布' }) }] : []),
    ...(submitDate(info.answer_check_time).timestamp ? [{ label: '答案查看时间', value: submitDate(info.answer_check_time).display }] : []),
    ...(info.is_late_submit != null ? [{ label: '允许补交', value: Number(info.is_late_submit) === 1 ? '是' : '否' }] : [])
  ]
  return {
    id: text(info.task_id) || taskId, name: text(info.task_name), raw: info, details, retrainEnabled,
    classes: classes.flatMap(item => {
      const row = object(item), id = text(row.id ?? row.class_id), classType = number(row.class_type) ?? 0
      const key = `${id}:${classType}`
      if (!/^\d{1,20}$/.test(id) || !Number.isInteger(classType) || classType < 0 || seen.has(key)) return []
      seen.add(key)
      const name = text(row.name ?? row.class_name), grade = text(row.grade_name)
      return [{ key, id, name: `${grade}${name}` || id, classType }]
    })
  }
}

function submitDate(value: unknown): { display: string; timestamp: number } {
  if (!value || String(value).startsWith('0001-')) return { display: '--', timestamp: 0 }
  const numeric = typeof value === 'number' || /^\d+$/.test(String(value)) ? Number(value) : null
  const date = new Date(numeric === null ? String(value) : numeric < 1e12 ? numeric * 1000 : numeric)
  if (!Number.isFinite(date.getTime()) || date.getTime() <= 0) return { display: '--', timestamp: 0 }
  const pad = (n: number): string => String(n).padStart(2, '0')
  return { display: `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`, timestamp: date.getTime() }
}

export function taskStudents(value: unknown): { students: TaskStudent[]; total: number } {
  const root = data(value), info = object(root.student_info)
  if (!('student_info' in root)) throw new Error('任务接口响应缺少 student_info 学生列表')
  if (info.list != null && !Array.isArray(info.list)) throw new Error('任务接口 student_info.list 格式不正确')
  const rows = Array.isArray(info.list) ? info.list : []
  const students = rows.map((item, index) => {
    const row = object(item), submitted = number(row.submit) === 1
    const completed = row.task_status == null ? submitted : (number(row.task_status) ?? 0) > 0
    const corrected = number(row.teacher_correct)
    const graded = row.grade_count == null ? submitted && corrected != null && corrected >= 0 : (number(row.grade_count) ?? 0) > 0
    const rawRate = graded ? number(row.score_rate) : null
    const date = submitDate(row.submit_time)
    return {
      id: text(row.student_id) || `row-${index}`, name: text(row.student_name) || '--', group: text(row.group_name),
      completed, submitted, submitTime: date.display, submitTimestamp: date.timestamp,
      scoreRate: rawRate != null && rawRate >= 0 ? Math.round(rawRate * 1000) / 10 : null,
      grading: !submitted ? '--' : corrected === -1 ? '未批完' : corrected == null ? '--' : '已批完'
    }
  })
  // 原页面默认按得分率降序显示。
  students.sort((a, b) => (b.scoreRate ?? -1) - (a.scoreRate ?? -1))
  return { students, total: number(info.total) ?? students.length }
}
