export interface TaskResource { key: string; id: string; name: string; questionResource: boolean }
export interface StudentQuestion {
  key: string; id: string; label: string; raw: Record<string, unknown> | null
  definition: Record<string, unknown> | null; children: StudentQuestion[]; status: string
}
export interface StudentStudyReport { questions: StudentQuestion[]; raw: Record<string, unknown> }

function object(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {}
}
function data(value: unknown): Record<string, unknown> { const root = object(value); return object(root.data ?? root) }
function id(row: Record<string, unknown>): string {
  const value = row.question_id ?? row.children_question_id ?? row.id
  return typeof value === 'string' || typeof value === 'number' ? String(value) : ''
}
function records(value: unknown, name: string): Record<string, unknown>[] {
  if (value == null) return []
  if (!Array.isArray(value) || value.some(item => item === null || typeof item !== 'object' || Array.isArray(item))) {
    throw new Error(`${name} 格式不正确，应为对象数组`)
  }
  return value as Record<string, unknown>[]
}
export function taskResources(value: unknown): TaskResource[] {
  const root = data(value)
  if (!('data' in root)) throw new Error('资源接口响应缺少 data 资源列表')
  const seen = new Set<string>()
  return records(root.data, '资源列表').map((row, index) => {
    const resourceId = String(row.resource_id ?? '')
    if (!/^\d{1,20}$/.test(resourceId)) throw new Error(`第 ${index + 1} 个资源缺少有效 resource_id`)
    if (seen.has(resourceId)) return null
    seen.add(resourceId)
    return { key: resourceId, id: resourceId, name: String(row.resource_name || `资源 ${index + 1}`),
      questionResource: row.resource_type == null || Number(row.resource_type) > 0 || Number(row.question_count) > 0 }
  }).filter((item): item is TaskResource => item !== null)
}

function questionStatus(raw: Record<string, unknown> | null): string {
  if (!raw) return '未返回作答'
  if (raw.submit != null && Number(raw.submit) === 0) return '未提交'
  if (Number(raw.teacher_correct) === -1) return '待批改'
  if (raw.teacher_correct != null) return ({ 0: '错误', 1: '半对', 2: '全对' } as Record<number, string>)[Number(raw.teacher_correct)] ?? '已提交'
  return raw.submit != null && Number(raw.submit) === 1 ? '已提交' : '状态未知'
}

// 作答记录按 ID 与题库小题匹配；题库存在但未返回作答的小题也显示在目录中。
function questionNode(raw: Record<string, unknown> | null, definition: Record<string, unknown> | null, key: string, label: string): StudentQuestion {
  const detail = object(raw?.question_detail ?? definition)
  const childRows = records(raw?.sub_question_info ?? raw?.children_response, '小题作答列表')
  const definitions = records(detail.subproblem, '题库小题列表')
  const used = new Set<number>()
  const childPairs: { raw: Record<string, unknown> | null; definition: Record<string, unknown> | null }[] = definitions.map((item, index) => {
    const questionId = id(item)
    let match = questionId ? childRows.findIndex((row, position) => !used.has(position) && id(row) === questionId) : -1
    if (match < 0 && !questionId && childRows[index] && !used.has(index)) match = index
    if (match >= 0) used.add(match)
    return { raw: match >= 0 ? childRows[match] : null, definition: item }
  })
  childRows.forEach((row, index) => { if (!used.has(index)) childPairs.push({ raw: row, definition: null }) })
  return {
    key, id: id(raw ?? {}) || id(definition ?? {}), label, raw,
    definition: Object.keys(detail).length ? detail : null,
    status: questionStatus(raw),
    children: childPairs.map((pair, index) => questionNode(pair.raw, pair.definition, `${key}/${index}`, `${label}-${index + 1}`))
  }
}
export function studentStudyReport(value: unknown): StudentStudyReport {
  const root = data(value)
  if (!('question_info' in root)) throw new Error('学习报告响应缺少 question_info 题目列表')
  return { raw: root, questions: records(root.question_info, '题目列表').map((row, index) => questionNode(row, null, String(index), String(index + 1))) }
}
export function flattenQuestions(questions: StudentQuestion[]): StudentQuestion[] {
  return questions.flatMap(question => [question, ...flattenQuestions(question.children)])
}
export function filterQuestions(questions: StudentQuestion[], query: string): StudentQuestion[] {
  const needle = query.trim()
  if (!needle) return questions
  return questions.flatMap(question => {
    if (question.id.includes(needle)) return [question]
    const children = filterQuestions(question.children, needle)
    return children.length ? [{ ...question, children }] : []
  })
}
