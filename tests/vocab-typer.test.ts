import { describe, expect, it } from 'vitest'
import {
  advanceTypingCursor,
  calcRemainingDays,
  formatBytes,
  formatFinishDate,
} from '../plugins/vocab-typer/logic'

describe('词刻背单词核心跟打与学习计划逻辑', () => {
  it('按总词量、已学词数与每日目标推算剩余学完天数和完结日期', () => {
    expect(calcRemainingDays(2416, 300, 40)).toBe(53)
    expect(calcRemainingDays(100, 100, 30)).toBe(0)
    expect(formatFinishDate(53, new Date(2026, 11, 29))).toBe('2027-02-20')
    expect(formatBytes(44879052)).toBe('42.8 MB')
  })

  it('支持单词及含空格短语逐字符跟打，也可在关闭空格校验时自动跨过空格', () => {
    // 开启短语空格校验：必须敲击空格键
    const step1 = advanceTypingCursor('give up', 3, 'e', true)
    expect(step1).toEqual({ matched: true, nextCursor: 4, completed: false })
    const wrongSpace = advanceTypingCursor('give up', 4, 'u', true)
    expect(wrongSpace).toEqual({ matched: false, nextCursor: 4, completed: false })
    const rightSpace = advanceTypingCursor('give up', 4, ' ', true)
    expect(rightSpace).toEqual({ matched: true, nextCursor: 5, completed: false })

    // 关闭短语空格校验：敲完词尾字母自动跨过中间空格
    const autoSkip = advanceTypingCursor('give up', 3, 'e', false)
    expect(autoSkip).toEqual({ matched: true, nextCursor: 5, completed: false })

    // 最后一个字母完成判定
    const finish = advanceTypingCursor('give up', 6, 'P', true)
    expect(finish).toEqual({ matched: true, nextCursor: 7, completed: true })
  })
})
