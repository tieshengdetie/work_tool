import { describe, expect, it } from 'vitest'
import { normalizeSingleQuestion } from '../plugins/question-lookup/single-question'

const sample = {
  question_id: '413418718646960', picture_url: ['https://example.com/front.jpg'],
  question_boxes: [{ x: 230, y: 2236, width: 2350, height: 1256, page: 1 }],
  answer_boxes: [[{ x: 1248, y: 2714, width: 187, height: 113, page: 1 }]],
  ocr_list: [{ x: 1954, y: 2712, width: 182, height: 100, page: 1, text: 'B' }],
}
describe('单题裁图 OCR 与答题框', () => {
  it('减去题框左上角，保留框尺寸、OCR 文本和原始数据', () => {
    const before = JSON.stringify(sample)
    const result = normalizeSingleQuestion(sample)
    expect(result.pages[0].answers).toEqual([{ x: 1018, y: 478, width: 187, height: 113 }])
    expect(result.pages[0].ocr).toEqual([{ x: 1724, y: 476, width: 182, height: 100, text: 'B' }])
    expect(result.pages[0].url).toBe(sample.picture_url[0])
    expect(result.skipped).toBe(0)
    expect(JSON.stringify(sample)).toBe(before)
  })
  it('跨页按 page 查原点，图片按题框数组顺序对应，支持稀疏页码、乱序 OCR 与嵌套答题框', () => {
    const result = normalizeSingleQuestion({
      picture_url: ['https://example.com/page3.jpg', 'https://example.com/page0.jpg'],
      question_boxes: [{ x: 400, y: 500, width: 600, height: 700, page: 3 }, { x: 10, y: 20, width: 800, height: 900, page: 0 }],
      answer_boxes: [[{ x: 15, y: 30, width: 50, height: 40, page: 0 }], [[{ x: 450, y: 570, width: 50, height: 40, page: 3 }]]],
      ocr_list: [{ x: 30, y: 40, width: 5, height: 5, page: 0, text: '第一页' }, { x: 420, y: 530, width: 5, height: 5, page: 3, text: '第四页' }],
    })
    expect(result.pages.map(p => [p.page, p.answers[0].x, p.answers[0].y, p.ocr[0].text])).toEqual([[3, 50, 70, '第四页'], [0, 5, 10, '第一页']])
  })
  it('跳过无对应 page 或无效坐标，不把缺失页码默认为第一页；保留越界坐标供裁图裁剪', () => {
    const result = normalizeSingleQuestion({ ...sample, answer_boxes: [[
      { x: 220, y: 2200, width: 60, height: 80, page: 1 }, { x: 0, y: 0, width: 10, height: 10, page: 2 },
      { x: 0, y: 0, width: 10, height: 10 }, { x: 300, y: 2300, width: 0, height: 10, page: 1 },
    ]] })
    expect(result.skipped).toBe(3)
    expect(result.pages[0].answers[0]).toMatchObject({ x: -10, y: -36, width: 60, height: 80 })
  })
  it('对缺少原图、无效题框和重复页码给出明确错误，空 OCR 和答题框正常显示图片', () => {
    expect(() => normalizeSingleQuestion({})).toThrow('question_boxes')
    expect(() => normalizeSingleQuestion({ ...sample, picture_url: [] })).toThrow('数量')
    expect(() => normalizeSingleQuestion({ ...sample, picture_url: ['javascript:alert(1)'] })).toThrow('HTTP')
    expect(() => normalizeSingleQuestion({ ...sample, question_boxes: [{ ...sample.question_boxes[0], width: 0 }] })).toThrow('有效坐标')
    expect(() => normalizeSingleQuestion({ ...sample, question_boxes: [sample.question_boxes[0], sample.question_boxes[0]], picture_url: ['https://example.com/1', 'https://example.com/2'] })).toThrow('重复')
    expect(normalizeSingleQuestion({ ...sample, answer_boxes: null, ocr_list: [] }).pages[0].answers).toEqual([])
  })
})
