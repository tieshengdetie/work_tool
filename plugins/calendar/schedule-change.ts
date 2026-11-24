import type { CalendarSchedule } from '../../src/shared/types'

const fields = ['id', 'date', 'title', 'time', 'endTime', 'notes'] as const
const conflict = '该日程已在其他窗口或设备修改，请重新载入后再操作'

function validTime(time: string): boolean { return time === '' || /^(?:[01][0-9]|2[0-3]):[0-5][0-9]$/.test(time) }

export function applyScheduleChange(events: CalendarSchedule[], date: string, expected: CalendarSchedule | null, event: CalendarSchedule | null): CalendarSchedule[] {
  const target = event ?? expected
  if (!target || !/^(?:19\d{2}|20\d{2}|2100)-\d{2}-\d{2}$/.test(date) || !Number.isFinite(Date.parse(date)) || new Date(date).toISOString().slice(0, 10) !== date || date < '1901-01-01') throw new Error('日程日期无效')
  if (target.date !== date || !target.id || target.id.length > 100 || expected && (expected.id !== target.id || expected.date !== date)) throw new Error('日程编号或日期无效')
  if (!target.title.trim() || [...target.title].length > 120 || [...target.notes].length > 2000) throw new Error('请填写日程标题（最多120字），备注最多2000字')
  if (!validTime(target.time) || !validTime(target.endTime) || target.endTime && (!target.time || target.endTime <= target.time)) throw new Error('结束时间必须晚于开始时间，跨天日程请分日期填写')
  const current = events.find(item => item.id === target.id)
  if (expected ? !current || fields.some(field => expected[field] !== current[field]) : current) throw new Error(conflict)
  const next = events.filter(item => item.id !== target.id)
  if (event) next.push(event)
  return next.sort((a, b) => a.date.localeCompare(b.date) || a.time.localeCompare(b.time) || a.id.localeCompare(b.id))
}
