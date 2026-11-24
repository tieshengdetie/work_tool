import { expect, it } from 'vitest'
import { applyScheduleChange } from '../plugins/calendar/schedule-change'

it('merges separate calendar entries and rejects a stale edit across windows', () => {
  const date = '2026-11-24'
  const initial = { id: 'a', date, title: '会议', notes: '', time: '09:30', endTime: '10:00' }
  const second = { ...initial, id: 'b', title: '复盘', time: '11:00', endTime: '11:30' }
  const changed = { ...initial, title: '更新会议' }
  const saved = applyScheduleChange([initial, second], date, initial, changed)
  expect(saved).toEqual([changed, second])
  expect(() => applyScheduleChange(saved, date, initial, null)).toThrow('其他窗口或设备')
  expect(applyScheduleChange(saved, date, changed, null)).toEqual([second])
  expect(() => applyScheduleChange([], date, null, { ...initial, endTime: '09:00' })).toThrow('结束时间')
})
