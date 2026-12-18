import { describe, expect, it } from 'vitest'
import { almanac, calendarDay, companyRestDay, daysBetween, holidayOn, monthGrid, monthHolidays, nextHoliday, periodDays, shiftDays, todayKey } from '../plugins/calendar/calendar'
import { holidayYears } from '../plugins/calendar/calendar-holidays'

describe('日历与官方放假调休', () => {
  it('公司大小周按周六日期单双号计算，周日休息，官方调休优先', () => {
    for (const key of ['2026-11-07', '2026-11-21', '2026-11-08', '2026-11-15', '2026-10-31', '2026-11-01']) expect(companyRestDay(key)).toBe(true)
    for (const key of ['2026-11-14', '2026-11-28', '2026-11-13', '2026-12-12']) expect(companyRestDay(key)).toBe(false)
    expect(companyRestDay('2026-05-09')).toBe(false) // 单号周六，但官方调休上班。
    expect(companyRestDay('2026-02-23')).toBe(true) // 工作日法定连休。
    expect(companyRestDay('2028-01-01')).toBe(true) // 未收录年份仍按公司规则计算。
    expect(companyRestDay('2028-01-08')).toBe(false)
  })
  it('按国务院通知收录 2025—2027 年，放假和调休日期不冲突且不重复', () => {
    for (const [year, restDays, workDays] of [[2025, 28, 5], [2026, 33, 6], [2027, 29, 5]]) {
      const entries = holidayYears[year].periods
      const rest = entries.flatMap(period => Array.from({ length: periodDays(period) }, (_, i) => shiftDays(period.start, i)))
      const work = entries.flatMap(period => period.workdays)
      expect(new Set(rest).size).toBe(restDays)
      expect(rest.length).toBe(restDays)
      expect(new Set(work).size).toBe(workDays)
      expect(work.every(key => !rest.includes(key) && holidayOn(key)?.kind === 'work')).toBe(true)
      expect(rest.every(key => holidayOn(key)?.kind === 'rest')).toBe(true)
      expect(holidayYears[year].source).toMatch(/^https:\/\/www.gov.cn\//)
    }
  })
  it('只标记正式公布的休班日，保留春节前后的周末上班及单日假期', () => {
    expect(holidayOn('2026-02-14')?.kind).toBe('work')
    expect(holidayOn('2026-02-15')?.kind).toBe('rest')
    expect(holidayOn('2026-02-23')?.kind).toBe('rest')
    expect(holidayOn('2026-02-28')?.kind).toBe('work')
    expect(holidayOn('2026-03-01')).toBeNull()
    expect(holidayOn('2027-06-09')?.kind).toBe('rest')
    expect(holidayOn('2027-06-08')).toBeNull()
    expect(holidayOn('2027-09-15')?.kind).toBe('rest')
    expect(holidayOn('2028-01-01')).toBeNull()
  })
  it('按年月假期筛选，包括跨月连休、不同月份的调休和中秋国庆合并假期', () => {
    expect(monthHolidays(2025, 2, '春节')[0].start).toBe('2025-01-28')
    expect(monthHolidays(2027, 1, '春节')[0].workdays).toContain('2027-01-31')
    expect(monthHolidays(2026, 9, '国庆节')[0].start).toBe('2026-10-01')
    expect(monthHolidays(2025, 10, '中秋节')).toEqual(monthHolidays(2025, 10, '国庆节'))
    expect(monthHolidays(2026, 3)).toEqual([])
    expect(monthHolidays(2028, 1)).toEqual([])
  })
  it('生成周一开始的 42 格月历，跨月、跨年、闰日和范围两端均可计算', () => {
    const march = monthGrid(2026, 3).flat()
    expect(march).toHaveLength(42)
    expect(march[0].key).toBe('2026-02-23')
    expect(march.at(-1)?.key).toBe('2026-04-05')
    expect(march.filter(day => day.month === 3)).toHaveLength(31)
    expect(monthGrid(2024, 2).flat().find(day => day.key === '2024-02-29')).toBeDefined()
    expect(monthGrid(2026, 12).flat().find(day => day.key === '2027-01-01')?.holiday?.kind).toBe('rest')
    expect(monthGrid(1901, 1).flat()).toHaveLength(42)
    expect(monthGrid(2100, 12).flat()).toHaveLength(42)
    expect(shiftDays('2026-12-31', 1)).toBe('2027-01-01')
    expect(shiftDays('2024-03-01', -1)).toBe('2024-02-29')
    expect(daysBetween('2026-12-31', '2027-01-01')).toBe(1)
  })
  it('显示准确的农历、春节端午日期、节气与黄历，普通节日不产生休班标记', () => {
    expect(calendarDay('2026-02-17')).toMatchObject({ lunarFull: '正月初一', label: '春节' })
    expect(calendarDay('2027-02-06').festivals).toContain('春节')
    expect(calendarDay('2026-06-19').festivals).toContain('端午节')
    expect(calendarDay('2026-04-05').term).toBe('清明')
    expect(calendarDay('2026-12-25').festivals).toContain('圣诞节')
    expect(calendarDay('2026-12-25').holiday).toBeNull()
    expect(almanac('2026-11-06').yi).not.toBe('')
    expect(todayKey(new Date(2026, 10, 6, 23, 59))).toBe('2026-11-06')
  })
  it('按名称查最近的春节，假期内保留本次，假期结束后跨年查找', () => {
    expect(nextHoliday('2026-02-23', '春节')?.period.start).toBe('2026-02-15')
    expect(nextHoliday('2026-02-24', '春节')?.period.start).toBe('2027-02-05')
    expect(nextHoliday('2026-12-16', '春节')?.period).toMatchObject({
      start: '2027-02-05', end: '2027-02-13', workdays: ['2027-01-31', '2027-02-14'],
    })
    expect(nextHoliday('2027-02-14', '春节')).toBeNull()
    expect(calendarDay('2027-02-05').label).toBe('除夕')
    expect(calendarDay('2027-02-06').label).toBe('春节')
  })
  it('从今天计算假期倒计时，包括假期中、年末跨年及未收录后续安排', () => {
    expect(nextHoliday('2026-12-31')).toMatchObject({ days: 1, ongoing: false, period: { start: '2027-01-01' } })
    expect(nextHoliday('2026-10-07')).toMatchObject({ days: 0, ongoing: true, period: { start: '2026-10-01' } })
    expect(nextHoliday('2026-10-08')?.period.start).toBe('2027-01-01')
    expect(nextHoliday('2028-01-01')).toBeNull()
  })
})
