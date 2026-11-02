import type { QuestionBox } from './student-images'
import type { StudentImages } from './student-images'

export interface RejudgePreview { key: number; requestText: string; responseText: string; scanReqId: string }
export interface RejudgeRenderInput { key: number; text: string }
export function requestImages(text: string): StudentImages | null {
  const request = parseRequest(text)
  const images = typeof request.stu_paper_image === 'string' ? [request.stu_paper_image] : request.stu_paper_image
  if (!Array.isArray(images) || !images.length) return null
  // 保留原有页序；缺少任一页地址时交给图片查询处理，避免后续页的坐标错位。
  if (!images.every(value => typeof value === 'string' && /^https?:\/\//i.test(value))) return null
  return { pages: images.map((url, index) => ({ index: index + 1, url, correctUrl: '', ocrUrl: '', mergedUrl: '', width: 0, height: 0 })), boxes: [], answerBoxes: [] }
}

export type JudgeStatus = 'true' | 'false' | 'partial' | 'unknown'
export interface JudgeBlank {
  id: string
  blankId: string
  subQuestion: string
  page: number | null
  status: JudgeStatus
  correctAnswer: string
  reason: string
  rects: Omit<QuestionBox, 'questionId' | 'page'>[]
}
export interface JudgeStudent { index: number; blanks: JudgeBlank[] }
export interface JudgeResult { students: JudgeStudent[]; limited: boolean; raw: unknown }
const object = (value: unknown): Record<string, unknown> => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {}
const list = (value: unknown): unknown[] => Array.isArray(value) ? value : []
export function rowRequest(row: Record<string, unknown>): unknown {
  const key = Object.keys(row).find(key => key.replace(/_/g, '').toLowerCase() === 'requestjson')
  return key ? row[key] : null
}
export function rowId(row: Record<string, unknown> | undefined, name: string): string {
  const key = Object.keys(row ?? {}).find(key => key.replace(/_/g, '').toLowerCase() === name.replace(/_/g, '').toLowerCase())
  const value = key && row ? row[key] : null
  return typeof value === 'string' || typeof value === 'number' ? String(value) : ''
}
// 保留原始对象文本中的大整数，只解开字符串编码及数据库可空包装。
export function requestBody(value: unknown): string {
  let current = value
  for (let i = 0; i < 6; i++) {
    if (typeof current === 'string') {
      const parsed = JSON.parse(current)
      if (parsed && typeof parsed === 'object' && !Array.isArray(parsed) && !('String' in parsed && 'Valid' in parsed)) return current
      current = parsed
    } else {
      const wrapper = object(current)
      if ('String' in wrapper && 'Valid' in wrapper) {
        if (!wrapper.Valid) throw new Error('RequestJson 为空')
        current = wrapper.String
      } else return JSON.stringify(parseRequest(current), null, 2)
    }
  }
  throw new Error('RequestJson 包装层级过多')
}
export function parseRequest(value: unknown): Record<string, unknown> {
  let parsed = value
  for (let i = 0; i < 3; i++) {
    if (typeof parsed === 'string') { parsed = JSON.parse(parsed); continue }
    const wrapper = object(parsed)
    if ('String' in wrapper && 'Valid' in wrapper) { if (!wrapper.Valid) throw new Error('RequestJson 为空'); parsed = wrapper.String; continue }
    break
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('RequestJson 必须是 JSON 对象')
  return parsed as Record<string, unknown>
}
function rect(value: unknown): JudgeBlank['rects'][number] | null {
  if (!Array.isArray(value) || value.length !== 4 || !value.every(n => typeof n === 'number' && Number.isFinite(n))) return null
  const [x, y, right, bottom] = value as number[]
  return x >= 0 && y >= 0 && right > x && bottom > y ? { x, y, width: right - x, height: bottom - y } : null
}
function identifier(value: unknown): string {
  return (typeof value === 'string' || typeof value === 'number') && String(value) !== '0' ? String(value) : ''
}
function blankReason(item: Record<string, unknown>, judge: Record<string, unknown>, page: number | null, pageBase: number): string {
  const processes = list(object(judge.judgeProcess).judgePerProcess).map(object)
  const reasonBase = processes.some(process => process.page_num === 0) ? 0 : pageBase
  const reasons = processes.filter(process => {
    // 仅在同一学生、子题内按空号关联；缺少 blankId 时兼容 boxIndex，不能按数组顺序配对。
    const blankId = identifier(item.blankId), processBlankId = identifier(process.blankId)
    const itemKey = blankId && processBlankId ? blankId : identifier(item.boxIndex) || blankId
    const processKey = blankId && processBlankId ? processBlankId : identifier(process.boxIndex) || processBlankId
    if (!itemKey || itemKey !== processKey) return false
    if (item.questionId != null && process.questionId != null && String(item.questionId) !== String(process.questionId)) return false
    if (typeof process.page_num === 'number' && page !== null && process.page_num - reasonBase + 1 !== page) return false
    return true
  }).map(process => typeof process.reason === 'string' ? process.reason.trim() : '').filter(Boolean)
  return [...new Set(reasons)].join('\n')
}
export function normalizeJudge(payload: unknown): JudgeResult {
  const response = object(payload)
  if ('code' in response && response.code !== 10000) throw new Error(`批改失败：${String(response.msg ?? response.code)}`)
  const data = object(response.data ?? response)
  const groups = Array.isArray(data.judges) && data.judges.length ? data.judges : Array.isArray(data.judge) ? [data.judge] : []
  if (!groups.length && !Array.isArray(data.judges) && !Array.isArray(data.judge) && data.isLimit !== 1) throw new Error('响应缺少 data.judges 或 data.judge 数组')
  const students = groups.map((group, studentIndex) => {
    const judges = Array.isArray(group) ? group : [group]
    const items = judges.flatMap((judge, groupIndex) => list(object(object(judge).correctProcess).correctPerProcess).map((item, index) => ({ item: object(item), judge: object(judge), groupIndex, index })))
    // 每空页码独立判断起始值；外层 page_num=0 不能改变内层 page_num=1 的含义。
    const explicitBase = items.some(({ item }) => item.page_num === 0) ? 0 : 1
    const parentBase = judges.some(judge => object(judge).page_num === 0) ? 0 : 1
    return { index: studentIndex, blanks: items.map(({ item, judge, groupIndex, index }): JudgeBlank => {
      const pageValue = item.page_num ?? judge.page_num
      const base = item.page_num != null ? explicitBase : parentBase
      const page = typeof pageValue === 'number' && Number.isInteger(pageValue) && pageValue >= base ? pageValue - base + 1 : null
      const status = String(item.judgeRes).toLowerCase()
      const positions = rect(item.position) ? [item.position] : list(item.position)
      return {
        id: `${studentIndex}-${groupIndex}-${index}`, blankId: String(item.blankId ?? item.boxIndex ?? index + 1),
        subQuestion: String(item.questionId || groupIndex + 1), page,
        status: status === 'true' || status === 'false' || status === 'partial' ? status : 'unknown',
        correctAnswer: typeof item.amendInfo === 'string' ? item.amendInfo : '',
        reason: blankReason(item, judge, page, explicitBase),
        rects: positions.map(rect).filter((v): v is JudgeBlank['rects'][number] => v !== null),
      }
    }) }
  })
  return { students, limited: data.isLimit === 1, raw: payload }
}
export const judgeSymbol = (status: JudgeStatus): string => ({ true: '√', false: '×', partial: '△', unknown: '?' }[status])
export const judgeLabel = (status: JudgeStatus): string => ({ true: '正确', false: '错误', partial: '半对', unknown: '未判定' }[status])
