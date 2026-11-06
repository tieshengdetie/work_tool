export interface CropRect { x: number; y: number; width: number; height: number }
export interface CropOcr extends CropRect { text: string }
export interface QuestionCrop {
  page: number
  url: string
  bounds: CropRect
  answers: CropRect[]
  ocr: CropOcr[]
}
export interface SingleQuestion { questionId: string; pages: QuestionCrop[]; skipped: number }
const object = (value: unknown): Record<string, unknown> => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {}
function rect(value: Record<string, unknown>): CropRect | null {
  if (!['x', 'y', 'width', 'height'].every(key => typeof value[key] === 'number' && Number.isFinite(value[key]))) return null
  const { x, y, width, height } = value as unknown as CropRect
  return width > 0 && height > 0 ? { x, y, width, height } : null
}
function httpUrl(value: unknown): string {
  if (typeof value !== 'string') return ''
  try { return ['http:', 'https:'].includes(new URL(value).protocol) ? value : '' } catch { return '' }
}
export function normalizeSingleQuestion(payload: unknown): SingleQuestion {
  const data = object(payload)
  if (!Array.isArray(data.question_boxes) || !data.question_boxes.length) throw new Error('question_boxes 必须包含至少一个题框')
  if (!Array.isArray(data.picture_url) || data.picture_url.length !== data.question_boxes.length) throw new Error('picture_url 图片数量必须与 question_boxes 题框数量一致，按数组顺序对应')
  const urls = data.picture_url
  const pages: QuestionCrop[] = data.question_boxes.map((value, index) => {
    const box = object(value), bounds = rect(box), url = httpUrl(urls[index])
    if (!bounds || !Number.isInteger(box.page) || Number(box.page) < 0) throw new Error(`第 ${index + 1} 个 question_boxes 题框缺少有效坐标或 page`)
    if (!url) throw new Error(`第 ${index + 1} 个 picture_url 不是有效的 HTTP/HTTPS 图片地址`)
    return { page: Number(box.page), url, bounds, answers: [], ocr: [] }
  })
  const byPage = new Map(pages.map(page => [page.page, page]))
  if (byPage.size !== pages.length) throw new Error('question_boxes 中 page 重复，无法确定该页对应的裁图原点')
  let skipped = 0
  function collect(value: unknown, ocr: boolean): void {
    if (Array.isArray(value)) { value.forEach(item => collect(item, ocr)); return }
    const item = object(value), bounds = rect(item), page = byPage.get(item.page as number)
    if (!bounds || !page) { skipped++; return }
    const local = { ...bounds, x: bounds.x - page.bounds.x, y: bounds.y - page.bounds.y }
    if (ocr) page.ocr.push({ ...local, text: typeof item.text === 'string' ? item.text : '' })
    else page.answers.push(local)
  }
  if (data.answer_boxes != null) collect(data.answer_boxes, false)
  if (data.ocr_list != null) collect(data.ocr_list, true)
  return { questionId: typeof data.question_id === 'string' || typeof data.question_id === 'number' ? String(data.question_id) : '', pages, skipped }
}
