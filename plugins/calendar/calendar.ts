import { Solar } from 'lunar-javascript'
import { holidayYears } from './calendar-holidays'
import type { HolidayName, HolidayPeriod } from './calendar-holidays'

export const minYear = 1901, maxYear = 2100
export const weekdays = ['一', '二', '三', '四', '五', '六', '日']
const dayMs = 86_400_000
export function dateKey(year: number, month: number, day: number): string {
  return `${year}-${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')}`
}
export function dateParts(key: string): [number, number, number] { return key.split('-').map(Number) as [number, number, number] }
function timestamp(key: string): number { const [y, m, d] = dateParts(key); return Date.UTC(y, m - 1, d) }
export function shiftDays(key: string, days: number): string {
  const date = new Date(timestamp(key) + days * dayMs)
  return dateKey(date.getUTCFullYear(), date.getUTCMonth() + 1, date.getUTCDate())
}
export function daysBetween(from: string, to: string): number { return Math.round((timestamp(to) - timestamp(from)) / dayMs) }
export function todayKey(now = new Date()): string { return dateKey(now.getFullYear(), now.getMonth() + 1, now.getDate()) }
export function monthLength(year: number, month: number): number { return new Date(Date.UTC(year, month, 0)).getUTCDate() }
export function periodName(period: HolidayPeriod): string { return period.names.join(' / ') }
export function periodDays(period: HolidayPeriod): number { return daysBetween(period.start, period.end) + 1 }
export function shortDate(key: string): string { const [, m, d] = dateParts(key); return `${m}月${d}日` }
export function periodRange(period: HolidayPeriod): string {
  return period.start === period.end ? shortDate(period.start) : `${shortDate(period.start)}—${shortDate(period.end)}`
}
export function holidayOn(key: string): { kind: 'rest' | 'work'; period: HolidayPeriod } | null {
  const year = dateParts(key)[0]
  for (const period of holidayYears[year]?.periods ?? []) {
    if (period.workdays.includes(key)) return { kind: 'work', period }
    if (key >= period.start && key <= period.end) return { kind: 'rest', period }
  }
  return null
}
export function companyRestDay(key: string): boolean {
  // 公司大小周按周六的公历日期单双号计算，每月重算；官方调休安排优先。
  const official = holidayOn(key)
  if (official) return official.kind === 'rest'
  const date = new Date(timestamp(key)), weekday = date.getUTCDay()
  return weekday === 0 || weekday === 6 && date.getUTCDate() % 2 === 1
}
export function monthHolidays(year: number, month: number, name: HolidayName | '' = ''): HolidayPeriod[] {
  const start = dateKey(year, month, 1), end = dateKey(year, month, monthLength(year, month))
  return (holidayYears[year]?.periods ?? []).filter(period => (!name || period.names.includes(name)) && (
    period.start <= end && period.end >= start || period.workdays.some(date => date >= start && date <= end)
  ))
}
export function nextHoliday(today: string, name?: HolidayName): { period: HolidayPeriod; days: number; ongoing: boolean } | null {
  const period = Object.values(holidayYears).flatMap(value => value.periods).sort((a, b) => a.start.localeCompare(b.start))
    .find(item => item.end >= today && (!name || item.names.includes(name)))
  return period ? { period, days: Math.max(0, daysBetween(today, period.start)), ongoing: today >= period.start } : null
}
export interface CalendarDay {
  key: string; year: number; month: number; day: number; weekday: number
  lunar: string; lunarFull: string; ganzhi: string; festivals: string[]; term: string; label: string
  holiday: ReturnType<typeof holidayOn>
}
const dayCache = new Map<string, CalendarDay>()
export function calendarDay(key: string): CalendarDay {
  const cached = dayCache.get(key)
  if (cached) return cached
  const [year, month, day] = dateParts(key)
  const solar = Solar.fromYmd(year, month, day), lunar = solar.getLunar()
  const lunarText = lunar.getDay() === 1 ? `${lunar.getMonthInChinese()}月` : lunar.getDayInChinese()
  const festivals = [...new Set([...lunar.getFestivals(), ...solar.getFestivals()])]
  const term = lunar.getJieQi()
  const result = { key, year, month, day, weekday: (new Date(timestamp(key)).getUTCDay() + 6) % 7,
    lunar: lunarText, lunarFull: `${lunar.getMonthInChinese()}月${lunar.getDayInChinese()}`,
    ganzhi: `${lunar.getYearInGanZhi()}年 · ${lunar.getYearShengXiao()}年`, festivals, term,
    label: festivals[0] || term || lunarText, holiday: holidayOn(key) }
  if (dayCache.size >= 600) dayCache.clear()
  dayCache.set(key, result)
  return result
}
export function monthGrid(year: number, month: number): CalendarDay[][] {
  const first = dateKey(year, month, 1)
  const offset = (new Date(timestamp(first)).getUTCDay() + 6) % 7
  const days = Array.from({ length: 42 }, (_, index) => calendarDay(shiftDays(first, index - offset)))
  return Array.from({ length: 6 }, (_, index) => days.slice(index * 7, index * 7 + 7))
}
export function almanac(key: string): { yi: string; ji: string } {
  const [year, month, day] = dateParts(key), lunar = Solar.fromYmd(year, month, day).getLunar()
  return { yi: lunar.getDayYi().join(' · '), ji: lunar.getDayJi().join(' · ') }
}
