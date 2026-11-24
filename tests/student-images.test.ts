import { describe, expect, it } from 'vitest'
import { boxPercent, defaultImageKind, extractStudentParams, imageFor, manualStudentImages, normalizeStudentImages, tokenIdentity } from '../plugins/question-lookup/student-images'

const payload = {
  code: 10000, data: {
    student_urls: [1, 2].map(index => ({
      index, url: `https://images.example/student-${index}.jpg`,
      merged_image_url: `https://images.example/merged-${index}.jpg`,
      draw_ocr_image: `https://images.example/ocr-${index}.jpg`,
      correct_url: `https://images.example/correct-${index}.jpg`,
      image_size: { width: 2480, height: 3507 },
    })),
    question_answer_infos: [
      { card_index: 1, question_id: '411535918003773', exist_spread_page: [1, 2], question_location: { question_location: [{ x: 96, y: 2150, width: 2150, height: 1149 }] } },
      { card_index: 2, question_id: '411535918003773', exist_spread_page: [1, 2], question_location: { question_location: [{ x: 216, y: 143, width: 2187, height: 1423 }] } },
      { card_index: 2, question_id: '411535218003719', question_location: { question_location: [{ x: 212, y: 1573, width: 2256, height: 1919 }, { x: 400, y: 2800, width: 20, height: 40 }] } },
    ],
  },
}

describe('手动载入学生图片', () => {
  it('按输入顺序载入原图，无需查询，并保留完整响应中的图层及坐标', () => {
    const urls = ['https://images.example/front.jpg?x=1&y=2', 'https://images.example/back.jpg']
    for (const text of [urls.join('\r\n'), JSON.stringify(urls), JSON.stringify({ stu_paper_image: urls })]) {
      const images = manualStudentImages(text)
      expect(images.pages.map(page => [page.index, page.url])).toEqual([[1, urls[0]], [2, urls[1]]])
      expect(imageFor(images.pages[0], 'rejudge')).toBe(urls[0])
    }
    expect(manualStudentImages(JSON.stringify(payload))).toEqual(normalizeStudentImages(payload))
    expect(manualStudentImages(JSON.stringify(payload.data))).toEqual(normalizeStudentImages(payload))
  })
  it('拒绝无效 JSON、空页面和缺页地址，防止翻页坐标错配', () => {
    expect(() => manualStudentImages('{invalid')).toThrow('JSON')
    expect(() => manualStudentImages('')).toThrow('请粘贴')
    expect(() => manualStudentImages('{"student_urls":[]}')).toThrow('没有可查看')
    expect(() => manualStudentImages('{"stu_paper_image":["https://images.example/a",null]}')).toThrow('不能省略')
    expect(() => manualStudentImages('javascript:alert(1)')).toThrow('HTTP')
    expect(() => manualStudentImages('{"question_url":["https://images.example/a"]}')).toThrow('stu_paper_image')
  })
})

describe('学生作答图查询', () => {
  it('二维码题卡的正反页题框及父子题答题框均按原图坐标偏移25像素，尺寸不变且不累计偏移', () => {
    const fixture = (cardType?: number) => ({ code: 10000, data: {
      card_type: cardType,
      student_urls: payload.data.student_urls.map((page, index) => ({ ...page, index })),
      question_answer_infos: [0, 1].map(card_index => ({
        card_index, question_id: '123',
        question_location: {
          question_location: [{ x: 100, y: 200, width: 300, height: 400 }],
          blanks_location: [{ x: 120, y: 230, width: 100, height: 50, page_num: card_index + 1, blank_index: 1 }],
        },
        child_info: [{ location: { blanks_location: [
          { x: 140, y: 260, width: 80, height: 40, blank_index: 2 },
          { x: 120, y: 230, width: 100, height: 50, blank_index: 1 },
        ] } }],
      })),
    } })
    const input = fixture(2)
    const snapshot = JSON.stringify(input)
    const shifted = normalizeStudentImages(input)
    const normal = normalizeStudentImages(fixture(1))
    const offset = <T extends { x: number; y: number }>(box: T): T => ({ ...box, x: box.x + 25, y: box.y + 25 })
    expect(shifted.boxes).toEqual(normal.boxes.map(offset))
    expect(shifted.answerBoxes).toEqual(normal.answerBoxes.map(offset))
    expect(shifted.boxes.map(box => box.page)).toEqual([1, 2])
    expect(shifted.answerBoxes.map(box => [box.page, box.blankIndex])).toEqual([[1, 1], [1, 2], [2, 1], [2, 2]])
    expect(shifted.pages).toEqual(normal.pages)
    expect(normalizeStudentImages(fixture())).toEqual(normal)
    expect(normalizeStudentImages(fixture(0))).toEqual(normal)
    expect(normalizeStudentImages(input)).toEqual(shifted)
    expect(JSON.stringify(input)).toBe(snapshot)
    expect(boxPercent(shifted.boxes[0], 2480, 3507)).toMatchObject({ left: `${125 / 2480 * 100}%`, top: `${225 / 3507 * 100}%` })
  })
  it('从嵌套 JSON、日志、URL 和转义文本提取原始编号', () => {
    for (const text of [
      '{"request":{"scan_req_id":18446744073709551615,"homework_id":111014}}',
      'scan_req_id=18446744073709551615 homework_id=111014',
      'https://example.test/?scan_req_id=18446744073709551615&homework_id=111014&mode=9',
      '{\\"scan_req_id\\":\\"18446744073709551615\\",\\"homework_id\\":111014}',
      '%7B%22scan_req_id%22%3A18446744073709551615%2C%22homework_id%22%3A111014%7D',
    ]) expect(extractStudentParams(text)).toEqual({ scanReqId: '18446744073709551615', homeworkId: '111014', error: '' })
  })
  it('不静默选择多个不同编号，不把缺失或非法参数当成成功', () => {
    expect(extractStudentParams('scan_req_id=1 scan_req_id=2 homework_id=3').error).toContain('多个')
    expect(extractStudentParams('scan_req_id=1 scan_req_id=1 homework_id=3').error).toBe('')
    expect(extractStudentParams('homework_id=3').scanReqId).toBe('')
    expect(extractStudentParams('scan_req_id=12abc homework_id=3').scanReqId).toBe('')
  })
  it('按每条记录的 card_index 分配跨页题目，不按 exist_spread_page 重复画框', () => {
    const data = normalizeStudentImages(payload)
    expect(data.pages).toHaveLength(2)
    expect(data.boxes.filter(box => box.page === 1)).toHaveLength(1)
    expect(data.boxes.filter(box => box.page === 2)).toHaveLength(3)
    expect(data.boxes[1].questionId).toBe(data.boxes[0].questionId)
    expect(data.boxes[1].y).toBe(143)
  })
  it('从 0 和从 1 开始的图片、题框及答题框映射到相同的正反页', () => {
    const fixture = (base: number, blankBase = base) => ({ code: 10000, data: {
      student_urls: payload.data.student_urls.map((page, i) => ({ ...page, index: i + base, origin_index: i })),
      question_answer_infos: [0, 1].map(i => ({
        card_index: i + base, question_id: String(i + 100), question_location: {
          question_location: [{ x: 100, y: 200 + i * 100, width: 300, height: 400 }],
          blanks_location: [{ x: 120, y: 230, width: 100, height: 50, page_num: i + blankBase, blank_index: 1 }],
        },
      })),
    } })
    const expected = normalizeStudentImages(fixture(1))
    expect(expected.pages.map(page => page.index)).toEqual([1, 2])
    expect(expected.boxes.map(box => box.page)).toEqual([1, 2])
    expect(expected.answerBoxes.map(box => box.page)).toEqual([1, 2])
    expect(normalizeStudentImages(fixture(0))).toEqual(expected)
    expect(normalizeStudentImages(fixture(0, 1))).toEqual(expected)
    const independent = fixture(1)
    independent.data.student_urls.forEach((page, i) => { page.index = i })
    expect(normalizeStudentImages(independent)).toEqual(expected)
  })
  it('card_index=0 对应第一面，缺失 page_num 时答题框沿用转换后的题目页码', () => {
    const response = { code: 10000, data: {
      student_urls: payload.data.student_urls,
      question_answer_infos: [0, 1].map(card_index => ({
        card_index, question_id: '123', question_location: {
          question_location: [{ x: 10, y: 20, width: 30, height: 40 }],
          blanks_location: [{ x: 10, y: 20, width: 15, height: 10, blank_index: card_index + 1 }],
        },
      })),
    } }
    const data = normalizeStudentImages(response)
    expect(data.boxes.map(box => box.page)).toEqual([1, 2])
    expect(data.answerBoxes.map(box => box.page)).toEqual([1, 2])
  })
  it('仅第二面有题目时，使用图片 index=0 判断 card_index=1 属于第二面', () => {
    const response = { code: 10000, data: {
      student_urls: payload.data.student_urls.map((page, i) => ({ ...page, index: i })),
      question_answer_infos: [{ card_index: 1, question_id: '123', question_location: {
        question_location: [{ x: 10, y: 20, width: 30, height: 40 }],
        blanks_location: [{ x: 10, y: 20, width: 15, height: 10 }],
      } }],
    } }
    const data = normalizeStudentImages(response)
    expect(data.pages.map(page => page.index)).toEqual([1, 2])
    expect(data.boxes.map(box => box.page)).toEqual([2])
    expect(data.answerBoxes.map(box => box.page)).toEqual([2])
  })
  it('从 0 开始时不把缺失或非法 card_index 当成第一页', () => {
    const response = { code: 10000, data: {
      student_urls: [{ index: 0 }],
      question_answer_infos: [undefined, null, -1, 0.5, 0].map(card_index => ({
        card_index, question_id: '123', question_location: {
          question_location: [{ x: 1, y: 2, width: 3, height: 4 }],
          blanks_location: [{ x: 1, y: 2, width: 3, height: 4 }],
        },
      })),
    } }
    const data = normalizeStudentImages(response)
    expect(data.boxes).toHaveLength(1)
    expect(data.answerBoxes).toHaveLength(1)
    expect(data.boxes[0].page).toBe(1)
  })
  it('默认显示合成图，各种图片不混用，没有批改图时使用题目框图', () => {
    const page = normalizeStudentImages(payload).pages[0]
    expect(defaultImageKind(page)).toBe('merged')
    expect(imageFor(page, 'merged')).toContain('merged-1')
    expect(imageFor(page, 'questions')).toContain('correct-1')
    expect(imageFor(page, 'rejudge')).toContain('student-1')
    expect(imageFor(page, 'ocr')).toContain('ocr-1')
    expect(defaultImageKind({ ...page, mergedUrl: '' })).toBe('questions')
    expect(defaultImageKind({ ...page, mergedUrl: '', correctUrl: '' })).toBe('ocr')
  })
  it('答题框优先按 page_num 分页，缺省回退 card_index，去除跨页重复坐标', () => {
    const blank = { x: 792, y: 546, width: 186, height: 54, page_num: 1, blank_index: 1 }
    const second = { x: 236, y: 216, width: 102, height: 109, page_num: 2, blank_index: 1 }
    const response = { code: 10000, data: { student_urls: payload.data.student_urls, question_answer_infos: [
      { question_id: '123', card_index: 1, question_location: { question_location: [], blanks_location: [blank, second] } },
      { question_id: '123', card_index: 2, question_location: { blanks_location: [blank, second, { x: 310, y: 454, width: 122, height: 121, blank_index: 2 }] } },
    ] } }
    const data = normalizeStudentImages(response)
    expect(data.answerBoxes).toHaveLength(3)
    expect(data.answerBoxes.filter(box => box.page === 1)).toHaveLength(1)
    expect(data.answerBoxes.filter(box => box.page === 2)).toHaveLength(2)
    expect(data.answerBoxes[2]).toMatchObject({ questionId: '123', page: 2, blankIndex: 2, x: 310 })
    expect(boxPercent(data.answerBoxes[0], 2480, 3507).left).toBe(`${792 / 2480 * 100}%`)
  })
  it('答题框允许为空，过滤无效尺寸、缺失坐标和无效页码', () => {
    const rect = { x: 1, y: 2, width: 3, height: 4 }
    const response = { code: 10000, data: { student_urls: [], question_answer_infos: [
      { question_id: '1', card_index: 1, question_location: { blanks_location: null } },
      { question_id: '2', card_index: 1, question_location: { blanks_location: [
        { ...rect, x: undefined }, { ...rect, width: 0 }, { ...rect, height: Infinity },
        { ...rect, y: -1 }, { ...rect, page_num: -1 }, { ...rect, page_num: 1.5 }, rect,
      ] } },
    ] } }
    expect(normalizeStudentImages(response).answerBoxes).toEqual([{ questionId: '2', page: 1, ...rect, blankIndex: null }])
  })
  it('大小题从子题 location 读取作答框，子题 id=0 关联父题，相同坐标只画一次', () => {
    const rect = { x: 270, y: 979, width: 1377, height: 629 }
    const blank = { ...rect, page_num: 1, blank_index: 1 }
    const response = { code: 10000, data: {
      student_urls: payload.data.student_urls,
      question_answer_infos: [{ question_id: '123', card_index: 1,
        question_location: { question_location: [rect], blanks_location: null as null | typeof blank[] },
        child_info: [0, 1].map(question_index => ({ question_index, question_id: 0, card_index: 1,
          location: { question_location: [rect], blanks_location: [blank] },
        })),
      }],
    } }
    const data = normalizeStudentImages(response)
    expect(data.boxes).toEqual([{ questionId: '123', page: 1, ...rect }])
    expect(data.answerBoxes).toEqual([{ questionId: '123', page: 1, ...rect, blankIndex: 1 }])
    expect(boxPercent(data.answerBoxes[0], 3064, 2121).left).toBe(`${270 / 3064 * 100}%`)
    response.data.question_answer_infos[0].question_location.blanks_location = [blank]
    expect(normalizeStudentImages(response).answerBoxes).toEqual(data.answerBoxes)
  })
  it('子题沿用父题页码，也支持独立 card_index 和优先 page_num，兼容嵌套子题', () => {
    const rect = { x: 10, y: 20, width: 30, height: 40 }
    const data = normalizeStudentImages({ code: 10000, data: {
      student_urls: payload.data.student_urls,
      question_answer_infos: [{ question_id: '123', card_index: 1, child_info: [
        { location: { blanks_location: [{ ...rect, blank_index: 1 }] } },
        { card_index: 2, location: { blanks_location: [{ ...rect, blank_index: 2 }] }, child_info: [
          { question_id: 0, location: { blanks_location: [{ ...rect, blank_index: 3 }] } },
        ] },
        { card_index: 1, location: { blanks_location: [{ ...rect, page_num: 2, blank_index: 4 }] } },
        null, { location: { blanks_location: [{ ...rect, width: 0 }] } },
      ] }],
    } })
    expect(data.answerBoxes.map(box => [box.questionId, box.page, box.blankIndex])).toEqual([
      ['123', 1, 1], ['123', 2, 2], ['123', 2, 3], ['123', 2, 4],
    ])
  })
  it('子题的零起始 card_index 和 page_num 参与整份响应的页码判断', () => {
    const rect = { x: 10, y: 20, width: 30, height: 40 }
    const data = normalizeStudentImages({ code: 10000, data: {
      student_urls: payload.data.student_urls,
      question_answer_infos: [{ question_id: '123', card_index: 1, child_info: [0, 1].map(card_index => ({
        card_index, question_id: 0,
        location: { blanks_location: [{ ...rect, page_num: card_index, blank_index: 1 }] },
      })) }],
    } })
    expect(data.answerBoxes.map(box => box.page)).toEqual([1, 2])
  })
  it('坐标按原始尺寸归一化，缩放不会改变百分比定位', () => {
    expect(boxPercent({ questionId: '1', page: 1, x: 248, y: 350.7, width: 1240, height: 1753.5 }, 2480, 3507))
      .toEqual({ left: '10%', top: '10%', width: '50%', height: '50%' })
    expect(boxPercent(normalizeStudentImages(payload).boxes[0], 0, 0)).toEqual({ display: 'none' })
  })
  it('处理空结果、业务错误、缺失字段、无效框和非 HTTP 图片地址', () => {
    expect(normalizeStudentImages({ code: 10000, data: { student_urls: [] } }).pages).toEqual([])
    expect(() => normalizeStudentImages({ code: 401, msg: '认证过期' })).toThrow('认证过期')
    expect(() => normalizeStudentImages({ code: 10000, data: {} })).toThrow('student_urls')
    const data = normalizeStudentImages({ code: 10000, data: {
      student_urls: [{ url: 'javascript:alert(1)' }],
      question_answer_infos: [{ question_id: '1', card_index: 1, question_location: { question_location: [{ x: 1, y: 1, width: -2, height: 100 }] } }],
    } })
    expect(data.pages[0].url).toBe('')
    expect(data.boxes).toEqual([])
  })
  it('从令牌识别用户信息，但不要求任意输入都能解码', () => {
    const token = `header.${Buffer.from(JSON.stringify({ user_id: '3508731541583064', user_type: '100' })).toString('base64url')}.signature`
    expect(tokenIdentity(token)).toEqual({ userId: '3508731541583064', userType: '100' })
    expect(tokenIdentity('invalid')).toBeNull()
  })
})
