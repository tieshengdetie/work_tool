import { describe, expect, it } from 'vitest'
import { normalizeJudge, parseRequest, requestBody, requestImages, rowId, rowRequest } from '../plugins/question-lookup/machine-judge'

const judge = (items: unknown[], page_num = 0) => ({ page_num, correctProcess: { correctPerProcess: items } })
const blank = (judgeRes: unknown, page_num: number, position: unknown = [[10, 20, 50, 60]]) => ({ judgeRes, page_num, position, amendInfo: '正确答案', blankId: 2, questionId: 0 })

describe('单题批改与粘贴渲染', () => {
  it('自动渲染使用请求中整页原图并保留页序，尺寸等待原图加载', () => {
    const images = requestImages('{"stu_paper_image":["https://example.com/front.jpg","https://example.com/back.jpg"]}')
    expect(images?.pages.map(page => [page.index, page.url, page.width, page.height])).toEqual([
      [1, 'https://example.com/front.jpg', 0, 0], [2, 'https://example.com/back.jpg', 0, 0],
    ])
    expect(images?.boxes).toEqual([])
    expect(requestImages('{"stu_paper_image":"https://example.com/front.jpg"}')?.pages).toHaveLength(1)
    expect(requestImages('{"stu_paper_image":["https://example.com/front.jpg",null]}')).toBeNull()
    expect(requestImages('{"stu_paper_image":["javascript:alert(1)"]}')).toBeNull()
    expect(requestImages('{}')).toBeNull()
  })
  it('真实响应结构：外层0、每空1独立归一，保留多处坐标和说明', () => {
    const result = normalizeJudge({ code: 10000, data: { judge: null, judges: [[judge([blank('true', 1), blank('false', 2, [[100, 200, 130, 230], [200, 300, 250, 340]]), blank('partial', 2)])]], isLimit: 0 } })
    const items = result.students[0].blanks
    expect(items.map(b => b.page)).toEqual([1, 2, 2])
    expect(items.map(b => b.status)).toEqual(['true', 'false', 'partial'])
    expect(items[1].rects).toEqual([{ x: 100, y: 200, width: 30, height: 30 }, { x: 200, y: 300, width: 50, height: 40 }])
    expect(items[0].correctAnswer).toBe('正确答案')
    expect(items[0].reason).toBe('')
    expect(items[0].subQuestion).toBe('1')
  })
  it('兼容data对象、judge单学生、0起始页码和布尔结果', () => {
    expect(normalizeJudge({ judge: [judge([blank(true, 0), blank(false, 1)])] }).students[0].blanks.map(b => [b.page, b.status])).toEqual([[1, 'true'], [2, 'false']])
  })
  it('按空号关联错因，容忍错因乱序、多条和重复，不把正确答案当作错因', () => {
    const result = normalizeJudge({ judge: [{
      ...judge([{ ...blank('false', 1), blankId: 1 }, { ...blank('partial', 1), blankId: 2 }, { ...blank('true', 1), blankId: 3 }]),
      judgeProcess: { judgePerProcess: [
        { blankId: 2, reason: '缺少步骤' }, { blankId: 1, reason: '单词拼写错误' },
        { blankId: 1, reason: '词性错误' }, { blankId: 1, reason: '单词拼写错误' },
        { blankId: 9, reason: '其他空的错因' }, { reason: '无空号，不能误关联' },
      ] },
    }] })
    expect(result.students[0].blanks.map(b => [b.correctAnswer, b.reason])).toEqual([
      ['正确答案', '单词拼写错误\n词性错误'], ['正确答案', '缺少步骤'], ['正确答案', ''],
    ])
  })
  it('相同空号的错因按学生、子题、页码隔离，兼容只有 boxIndex 的错因', () => {
    const withReasons = (answer: unknown[], reasons: unknown[]) => ({ ...judge(answer), judgeProcess: { judgePerProcess: reasons } })
    const result = normalizeJudge({ judges: [[
      withReasons([{ ...blank('false', 1), boxIndex: 2 }, { ...blank('false', 2), boxIndex: 2 }], [
        { boxIndex: '2', page_num: 2, reason: '第二页错因' },
        { blankId: 2, page_num: 1, reason: '第一页错因' },
        { blankId: 2, page_num: 1, questionId: 99, reason: '其他题' },
      ]),
      withReasons([{ ...blank('false', 1), questionId: 5 }], [{ blankId: 2, questionId: 5, reason: '子题错因' }]),
    ], [withReasons([blank('false', 1)], [{ blankId: 2, reason: '其他学生错因' }])]] })
    expect(result.students[0].blanks.map(b => b.reason)).toEqual(['第一页错因', '第二页错因', '子题错因'])
    expect(result.students[1].blanks[0].reason).toBe('其他学生错因')
  })
  it('多学生和子题分开保存，不丢弃无坐标或未知结果', () => {
    const result = normalizeJudge({ judges: [[judge([blank('true', 1)]), judge([blank('pending', 1, [[5, 5, 1, 1], [NaN, 0, 1, 2]])])], [judge([blank('partial', 2, [10, 20, 30, 40])])]], isLimit: 1 })
    expect(result.students.map(s => s.blanks.length)).toEqual([2, 1])
    expect(result.students[0].blanks[1]).toMatchObject({ status: 'unknown', rects: [], subQuestion: '2' })
    expect(result.students[1].blanks[0].rects).toHaveLength(1)
    expect(result.limited).toBe(true)
    expect(normalizeJudge({ judges: null, judge: null, isLimit: 1 })).toMatchObject({ limited: true, students: [] })
    expect(() => normalizeJudge({ code: 500, msg: '模型不可用' })).toThrow('模型不可用')
    expect(() => normalizeJudge({ data: {} })).toThrow('judges')
  })
  it('原始请求的大整数不重编码，同时支持数据库包装', () => {
    const raw = '{"student_id":18446744073709551615,"question_id":"12"}'
    for (const value of [raw, JSON.stringify(raw), { String: raw, Valid: true }, JSON.stringify({ String: raw, Valid: true })]) expect(requestBody(value)).toBe(raw)
    expect(parseRequest({ String: '{"question_id":"12"}', Valid: true }).question_id).toBe('12')
    expect(() => requestBody({ String: '', Valid: false })).toThrow('为空')
    expect(() => requestBody('[]')).toThrow('对象')
    expect(rowRequest({ request_json: raw })).toBe(raw)
    expect(rowId({ ScanReqId: '123' }, 'scan_req_id')).toBe('123')
  })
})
