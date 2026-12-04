import { describe, expect, it } from 'vitest'
import jsonTools from '../plugins/json-tools/manifest.json'
import { formatJson, JsonNumber, jsonTreeText, jsonTreeValue } from '../plugins/sdk/json-document'
import { entries, inputMatches, type Manifest } from '../src/renderer/src/extensions'

describe('独立 JSON 文档', () => {
  it('只自动识别合法对象和数组，排除纯数字编号、字符串和其他标量', () => {
    const index = entries([{ manifest: jsonTools as Manifest, iconUrl: '', source: 'official', installed: true, enabled: true, catalogVersion: null, running: 0 }])
    const isClipboardJson = (text: string) => inputMatches(index, text).some(entry => entry.key === 'json-tools/match')
    const maxJsonBytes = 1024 * 1024
    for (const value of ['{}', '[]', '\ufeff {"值":1} \n', '[300388509,true,null,"文本"]', '{"id":300388509}']) expect(isClipboardJson(value)).toBe(true)
    for (const value of ['', 'JSON', '日历', '{bad}', '{"a":1,}', 'undefined', '300388509', 'null', 'true', 'false', '0', '-1', '1.5', '1e3', '"文本"', '"{}"', '{} trailing', '[1,]']) expect(isClipboardJson(value)).toBe(false)
    expect(isClipboardJson(JSON.stringify({ text: 'a'.repeat(maxJsonBytes) }))).toBe(false)
    expect(isClipboardJson(JSON.stringify({ text: '中'.repeat(maxJsonBytes / 2) }))).toBe(false)
  })
  it('格式化和压缩保留原始数字、指数、转义、字段顺序及字符串内的空白', () => {
    const input = '{"z":18446744073709551615,"negative":-9007199254740993,"decimal":1.2300e+20,"s":"a b \\n \\\" { }", "arr":[{},[],null,true,false],"__proto__":1}'
    const compact = formatJson(input, true)
    expect(compact).toContain('18446744073709551615')
    expect(compact).toContain('-9007199254740993')
    expect(compact).toContain('1.2300e+20')
    expect(compact.startsWith('{"z":')).toBe(true)
    expect(JSON.parse(compact)).toEqual(JSON.parse(input))
    const formatted = formatJson(input)
    expect(formatted).toContain('\n  "z": 18446744073709551615,')
    expect(formatJson(formatted, true)).toBe(compact)
    expect(formatJson('{}')).toBe('{}')
    expect(formatJson('[1,[]]')).toBe('[\n  1,\n  []\n]')
    expect(() => formatJson('{bad}', true)).toThrow()
  })
  it('树预览保留所有数字的字面值，包括大整数且不与普通字符串标记冲突', () => {
    const result = jsonTreeValue('{"id":18446744073709551615,"n":1.200e+25,"s":"__worktool_json_number__42","escaped":"\\u005f_worktool_json_number___43","array":[-0]}') as Record<string, unknown>
    expect(result.id).toBeInstanceOf(JsonNumber)
    expect((result.id as JsonNumber).raw).toBe('18446744073709551615')
    expect((result.n as JsonNumber).raw).toBe('1.200e+25')
    expect(result.s).toBe('__worktool_json_number__42')
    expect(result.escaped).toBe('__worktool_json_number___43')
    expect(((result.array as JsonNumber[])[0]).raw).toBe('-0')
    expect(jsonTreeValue('null')).toBeNull()
  })
  it('编辑树节点后可重新生成 JSON，并保留大整数原文', () => {
    const value = jsonTreeValue('{"id":18446744073709551615,"ok":true,"items":[1,"文本"]}')
    expect(jsonTreeText(value)).toBe('{"id":18446744073709551615,"ok":true,"items":[1,"文本"]}')
  })
})
