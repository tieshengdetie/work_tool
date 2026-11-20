import { describe, expect, it } from 'vitest'
import { hasUnsavedJson, registerJsonEditor, rememberJsonDraft, takeJsonDraft } from '../src/renderer/src/json-session'

describe('JSON 临时编辑内容', () => {
  it('切换页面只保留原始文本，恢复取走草稿，清空后不再提示', () => {
    rememberJsonDraft('{"id":18446744073709551615,')
    expect(hasUnsavedJson()).toBe(true)
    expect(takeJsonDraft()).toBe('{"id":18446744073709551615,')
    expect(takeJsonDraft()).toBeNull()
    const stop = registerJsonEditor(() => true)
    expect(hasUnsavedJson()).toBe(true)
    stop()
    rememberJsonDraft('  ')
    expect(hasUnsavedJson()).toBe(false)
  })
})
