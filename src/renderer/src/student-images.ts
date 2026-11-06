export interface AnswerPage {
  index: number
  url: string
  correctUrl: string
  ocrUrl: string
  mergedUrl: string
  width: number
  height: number
}
export interface QuestionBox {
  questionId: string
  page: number
  x: number
  y: number
  width: number
  height: number
}
export interface AnswerBox extends QuestionBox { blankIndex: number | null }
export interface StudentImages { pages: AnswerPage[]; boxes: QuestionBox[]; answerBoxes: AnswerBox[] }
export type AnswerImageKind = 'merged' | 'ocr' | 'questions' | 'rejudge'

function object(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {}
}
function number(value: unknown): number { return typeof value === 'number' && Number.isFinite(value) ? value : 0 }
function url(value: unknown): string {
  if (typeof value !== 'string') return ''
  try { return /^https?:$/.test(new URL(value).protocol) ? value : '' } catch { return '' }
}

// 从原始文本匹配数字，避免 JSON.parse 把超过 JS 安全范围的编号舍入。
export function extractStudentParams(text: string): { scanReqId: string; homeworkId: string; error: string } {
  const variants = [text.replace(/[\u200b\ufeff]/g, ''), text.replace(/\\(["'])/g, '$1')]
  try { variants.push(decodeURIComponent(text)) } catch { /* 日志未必是 URL 编码 */ }
  const find = (key: string): string[] => {
    const regex = new RegExp(`["'\x60]?${key}["'\x60]?\\s*[:=：]\\s*(?:["']\\s*)?(\\d+)(?=["'\\s,}&;\\]\\)\\x60]|$)`, 'gi')
    return [...new Set(variants.flatMap(value => Array.from(value.matchAll(regex), match => match[1])))]
  }
  const scans = find('scan_req_id'), homeworks = find('homework_id')
  const conflicts = [scans.length > 1 ? 'scan_req_id' : '', homeworks.length > 1 ? 'homework_id' : ''].filter(Boolean)
  return {
    scanReqId: scans.length === 1 ? scans[0] : '',
    homeworkId: homeworks.length === 1 ? homeworks[0] : '',
    error: conflicts.length ? `发现多个不同的 ${conflicts.join('、')}，请在下方手动指定。` : '',
  }
}

export function tokenIdentity(token: string): { userId: string; userType: string } | null {
  try {
    const segment = token.trim().split('.')[1].replace(/-/g, '+').replace(/_/g, '/')
    const claims = JSON.parse(atob(segment.padEnd(Math.ceil(segment.length / 4) * 4, '=')))
    const userId = String(claims.user_id ?? ''), userType = String(claims.user_type ?? '100')
    return /^\d+$/.test(userId) && /^\d+$/.test(userType) ? { userId, userType } : null
  } catch { return null }
}

export function manualStudentImages(text: string): StudentImages {
  const input = text.trim()
  if (!input) throw new Error('请粘贴图片地址或图片数据 JSON')
  let payload: unknown
  try { payload = JSON.parse(input) } catch {
    if (input.startsWith('{') || input.startsWith('[')) throw new Error('图片数据 JSON 格式无效')
    payload = input.split(/\r?\n/).map(url => url.trim()).filter(Boolean)
  }
  const data = object(payload)
  if (Array.isArray(data.student_urls) || Array.isArray(object(data.data).student_urls)) {
    const result = normalizeStudentImages('data' in data ? data : { code: 10000, data })
    if (!result.pages.length) throw new Error('图片数据中没有可查看的页面')
    return result
  }
  const urls = typeof payload === 'string' ? [payload] : Array.isArray(payload) ? payload
    : typeof data.stu_paper_image === 'string' ? [data.stu_paper_image] : data.stu_paper_image
  if (!Array.isArray(urls) || !urls.length) throw new Error('请提供图片地址、stu_paper_image 或含 student_urls 的图片响应 JSON')
  if (!urls.every(url => {
    try { return typeof url === 'string' && ['http:', 'https:'].includes(new URL(url).protocol) } catch { return false }
  })) throw new Error('每页必须是有效的 HTTP/HTTPS 图片地址，不能省略中间页')
  return { pages: urls.map((url, index) => ({ index: index + 1, url, correctUrl: url, mergedUrl: '', ocrUrl: '', width: 0, height: 0 })), boxes: [], answerBoxes: [] }
}

export function normalizeStudentImages(payload: unknown): StudentImages {
  const response = object(payload)
  if (response.code !== 10000) throw new Error(`查询失败：${String(response.msg ?? '接口未返回成功结果')}`)
  const data = object(response.data)
  if (!Array.isArray(data.student_urls)) throw new Error('接口响应缺少 student_urls 数组')
  // 二维码题卡以左上角黑色定位块为坐标原点，转换为整页原图坐标后再按比例显示。
  const coordinateOffset = data.card_type === 2 ? 25 : 0
  const imageItems = data.student_urls
  const questions = Array.isArray(data.question_answer_infos) ? data.question_answer_infos : []
  const entries: { questionId: unknown; cardIndex: unknown; location: Record<string, unknown>; drawQuestion: boolean }[] = []
  const collect = (items: unknown[], parent?: { questionId: unknown; cardIndex: unknown }): void => {
    for (const item of items) {
      const question = object(item)
      const entry = {
        questionId: parent ? parent.questionId : question.question_id,
        cardIndex: parent ? question.card_index ?? parent.cardIndex : question.card_index,
        location: object(parent ? question.location : question.question_location),
        drawQuestion: !parent,
      }
      entries.push(entry)
      if (Array.isArray(question.child_info)) collect(question.child_info, entry)
    }
  }
  // 子题 question_id 可能为 0，作答框始终关联所属父题，页码缺省时继承父题。
  collect(questions)
  // index / card_index 都存在从 0 或从 1 开始的数据；origin_index 不参与判断。
  const imageBase = imageItems.some(item => object(item).index === 0) ? 0 : 1
  const cardBase = entries.some(entry => entry.cardIndex === 0) ? 0
    : imageItems.length > 0 && entries.some(entry => entry.cardIndex === imageItems.length) ? 1
      : imageBase
  // page_num 可独立采用从 1 开始的页码，不能直接套用 card_index 的偏移。
  const blankBase = entries.some(entry => {
    const blanks = entry.location.blanks_location
    return Array.isArray(blanks) && blanks.some(blank => object(blank).page_num === 0)
  }) ? 0 : 1
  const pageNumber = (value: unknown, base: number): number | null =>
    typeof value === 'number' && Number.isInteger(value) && value >= base ? value - base + 1 : null
  const pages: AnswerPage[] = imageItems.map((item, i) => {
    const page = object(item), size = object(page.image_size)
    return {
      index: pageNumber(page.index, imageBase) ?? i + 1,
      url: url(page.url) || url(page.scan_src_url),
      correctUrl: url(page.correct_url), ocrUrl: url(page.draw_ocr_image), mergedUrl: url(page.merged_image_url),
      width: number(size.width), height: number(size.height),
    }
  })
  const boxes: QuestionBox[] = []
  const answerBoxes: AnswerBox[] = []
  const seenAnswers = new Set<string>()
  const validRect = (rect: Record<string, unknown>): boolean =>
    ['x', 'y', 'width', 'height'].every(key => typeof rect[key] === 'number' && Number.isFinite(rect[key]))
    && number(rect.x) >= 0 && number(rect.y) >= 0 && number(rect.width) > 0 && number(rect.height) > 0
  for (const entry of entries) {
    const cardPage = pageNumber(entry.cardIndex, cardBase)
    const locationData = entry.location
    const locations = entry.drawQuestion ? locationData.question_location : []
    const id = entry.questionId
    if (!(typeof id === 'string' && /^\d+$/.test(id)) && !(typeof id === 'number' && Number.isSafeInteger(id))) continue
    for (const location of Array.isArray(locations) ? locations : []) {
      const rect = object(location)
      if (!validRect(rect) || cardPage === null) continue
      const box: QuestionBox = {
        questionId: String(id), page: cardPage,
        x: number(rect.x) + coordinateOffset, y: number(rect.y) + coordinateOffset, width: number(rect.width), height: number(rect.height),
      }
      if (box.page > 0 && box.x >= 0 && box.y >= 0 && box.width > 0 && box.height > 0) boxes.push(box)
    }
    for (const location of Array.isArray(locationData.blanks_location) ? locationData.blanks_location : []) {
      const rect = object(location)
      if (!validRect(rect)) continue
      // 答题框以自身 page_num 为准；未提供页码时使用所属题目的 card_index。
      const page = rect.page_num == null ? cardPage : pageNumber(rect.page_num, blankBase)
      if (page === null) continue
      const box: AnswerBox = {
        questionId: String(id), page,
        x: number(rect.x) + coordinateOffset, y: number(rect.y) + coordinateOffset, width: number(rect.width), height: number(rect.height),
        blankIndex: Number.isInteger(rect.blank_index) && number(rect.blank_index) > 0 ? number(rect.blank_index) : null,
      }
      // 跨页题目可能在多条记录中重复携带相同的答题框。
      const key = JSON.stringify([box.questionId, box.page, box.x, box.y, box.width, box.height, box.blankIndex])
      if (!seenAnswers.has(key)) { seenAnswers.add(key); answerBoxes.push(box) }
    }
  }
  return { pages, boxes, answerBoxes }
}

export function imageFor(page: AnswerPage, kind: AnswerImageKind): string {
  // 重批坐标来自学生作答原图，不能叠加到题目框图上。
  return { merged: page.mergedUrl, ocr: page.ocrUrl, rejudge: page.url, questions: page.correctUrl }[kind]
}
export function defaultImageKind(page: AnswerPage): AnswerImageKind {
  return (['merged', 'questions', 'ocr'] as const).find(kind => imageFor(page, kind)) ?? 'questions'
}

export function boxPercent(box: QuestionBox, width: number, height: number): Record<string, string> {
  if (width <= 0 || height <= 0) return { display: 'none' }
  return { left: `${box.x / width * 100}%`, top: `${box.y / height * 100}%`, width: `${box.width / width * 100}%`, height: `${box.height / height * 100}%` }
}
