import { describe, expect, it } from 'vitest'
import { formatJson, jsonTreeValue } from '../plugins/sdk/json-document'
import { buildJsonLines, formatJsonValue, serializeSelectedJsonLines } from '../plugins/sdk/json-tree'

const sampleText = JSON.stringify({
  scan_req_id: ['383481822879865'],
  answer_boxes: [
    {
      box_id: 1,
      coords: [10, 20, 100, 200],
    },
  ],
  request_type: 0,
})

describe('JsonTree 折叠节点复制与选区还原', () => {
  it('formatJsonValue 与 formatJson 输出一致并保留大整数精度', () => {
    const raw = '{"id":18446744073709551615,"emptyArr":[],"emptyObj":{},"nested":{"flag":true,"list":[-0,1.2300e+20,null]}}'
    const tree = jsonTreeValue(raw)
    expect(formatJsonValue(tree)).toBe(formatJson(raw))
  })

  it('仅划选折叠块 [ … 1 项 ] 时还原为完整的独立 JSON 数组', () => {
    const tree = jsonTreeValue(sampleText)
    const lines = buildJsonLines(tree, new Set(['["answer_boxes"]']))
    const foldedLine = lines.find(line => line.label === 'answer_boxes')!
    expect(foldedLine.collapsed).toBe(true)

    const copied = serializeSelectedJsonLines([
      { line: foldedLine, open: '[', summary: '… 1 项', close: ']' },
    ])
    expect(copied).toBe(
      '[\n'
      + '  {\n'
      + '    "box_id": 1,\n'
      + '    "coords": [\n'
      + '      10,\n'
      + '      20,\n'
      + '      100,\n'
      + '      200\n'
      + '    ]\n'
      + '  }\n'
      + ']',
    )
  })

  it('划选整行折叠字段（含键名和末尾逗号）时完整还原键值对', () => {
    const tree = jsonTreeValue('{"answer_boxes":[{"id":18446744073709551615}],"next":1}')
    const lines = buildJsonLines(tree, new Set(['["answer_boxes"]']))
    const foldedLine = lines.find(line => line.label === 'answer_boxes')!

    const copied = serializeSelectedJsonLines([
      {
        line: foldedLine,
        key: '"answer_boxes"',
        colon: ':',
        open: '[',
        summary: '… 1 项',
        close: ']',
        comma: ',',
      },
    ])
    expect(copied).toBe(
      '"answer_boxes": [\n'
      + '  {\n'
      + '    "id": 18446744073709551615\n'
      + '  }\n'
      + '],',
    )
  })

  it('仅划选折叠行上的键名或普通字符串局部文本时不额外展开折叠内容', () => {
    const tree = jsonTreeValue(sampleText)
    const lines = buildJsonLines(tree, new Set(['["answer_boxes"]']))
    const foldedLine = lines.find(line => line.label === 'answer_boxes')!
    const stringItemLine = lines.find(line => line.kind === 'primitive' && line.arrayItem)!

    expect(serializeSelectedJsonLines([{ line: foldedLine, key: '"answer_boxes"' }])).toBe('"answer_boxes"')
    expect(serializeSelectedJsonLines([{ line: stringItemLine, value: '383481822' }])).toBe('383481822')
  })

  it('跨多行同时包含展开行与折叠行时，保持相对缩进并自动展开折叠节点', () => {
    const tree = jsonTreeValue(sampleText)
    const lines = buildJsonLines(tree, new Set(['["answer_boxes"]']))
    // lines: 0:{ , 1:"scan_req_id": [ , 2:"383481822879865" , 3:], , 4:"answer_boxes": […], , 5:"request_type": 0 , 6:}
    const copied = serializeSelectedJsonLines([
      { line: lines[1], key: '"scan_req_id"', colon: ':', open: '[' },
      { line: lines[2], value: '"383481822879865"' },
      { line: lines[3], close: ']', comma: ',' },
      { line: lines[4], key: '"answer_boxes"', colon: ':', open: '[', summary: '… 1 项', close: ']', comma: ',' },
      { line: lines[5] }, // 尾部未实际选中字符的边界行应被忽略
    ])

    expect(copied).toBe(
      '"scan_req_id": [\n'
      + '  "383481822879865"\n'
      + '],\n'
      + '"answer_boxes": [\n'
      + '  {\n'
      + '    "box_id": 1,\n'
      + '    "coords": [\n'
      + '      10,\n'
      + '      20,\n'
      + '      100,\n'
      + '      200\n'
      + '    ]\n'
      + '  }\n'
      + '],',
    )
  })
})
