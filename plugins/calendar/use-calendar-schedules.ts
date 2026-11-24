import { computed, onMounted, onUnmounted, ref, watch, type ComputedRef, type Ref } from 'vue'
import type { CalendarSchedule } from '../../src/shared/types'
import { desktop, unwrap } from '../sdk/desktop'
import { storage } from '../sdk'
import { applyScheduleChange } from './schedule-change'
import { pageActive } from '../sdk/page-activity'

function decodeEvents(value: unknown, month: string): CalendarSchedule[] {
  if (value === null) return []
  if (!Array.isArray(value) || value.some(event => !event || typeof event !== 'object' ||
    !['id', 'date', 'title', 'time', 'endTime', 'notes'].every(key => typeof event[key] === 'string') || !event.date.startsWith(month + '-'))) {
    throw new Error('已保存的日程格式无效，请检查数据后重新载入')
  }
  return value
}
export function useCalendarSchedules(months: ComputedRef<string[]>, selected: Ref<string>) {
  const events = ref<CalendarSchedule[]>([]), ready = ref(false), busy = ref(false), error = ref('')
  const showCompanyRest = ref(true)
  let revision = 0, disposed = false, refreshPending = false, stopChanged: (() => void) | undefined
  const counts = computed(() => events.value.reduce<Record<string, number>>((result, event) => { result[event.date] = (result[event.date] ?? 0) + 1; return result }, {}))
  const dayEvents = computed(() => events.value.filter(event => event.date === selected.value).sort((a, b) => a.time.localeCompare(b.time) || a.id.localeCompare(b.id)))
  async function refresh(): Promise<void> {
    if (disposed || !pageActive.value) return
    if (busy.value) { refreshPending = true; return }
    refreshPending = false
    const request = ++revision, visibleMonths = [...months.value]
    ready.value = false
    try {
      const [settings, ...values] = await Promise.all([
        desktop.pluginGet('calendar', 'preferences'),
        ...visibleMonths.map(month => desktop.pluginGet('calendar', `schedules.${month}`)),
      ])
      const preference = unwrap(settings) as { showCompanyRest?: boolean } | null
      const loaded = values.flatMap((value, index) => decodeEvents(unwrap(value), visibleMonths[index]))
      if (disposed || !pageActive.value || request !== revision) return
      events.value = loaded; showCompanyRest.value = preference?.showCompanyRest !== false; ready.value = true; error.value = ''
    } catch (reason) { if (!disposed && request === revision) error.value = (reason as Error).message }
  }
  async function save(expected: CalendarSchedule | null, event: CalendarSchedule | null): Promise<boolean> {
    if (!ready.value || busy.value) return false
    const date = (event ?? expected)!.date
    busy.value = true; revision++; error.value = ''
    try {
      const month = date.slice(0, 7)
      const key = `schedules.${month}`
      let result: CalendarSchedule[] | undefined
      for (let attempt = 0; attempt < 3; attempt++) {
        const current = unwrap(await storage.get<CalendarSchedule[]>(key))
        const next = applyScheduleChange(decodeEvents(current, month), date, expected, event)
        if (unwrap(await storage.compareAndSet(key, current, next))) { result = next; break }
      }
      if (!result) throw new Error('本月日程正在更新，请重新载入后再操作')
      if (!disposed) events.value = [...events.value.filter(item => !item.date.startsWith(date.slice(0, 7))), ...result]
      return true
    } catch (reason) { if (!disposed) error.value = (reason as Error).message; return false }
    finally { busy.value = false; if (refreshPending) void refresh() }
  }
  async function toggleCompanyRest(value: boolean): Promise<void> {
    if (!ready.value || busy.value) return
    busy.value = true; revision++; error.value = ''
    try {
      unwrap(await desktop.pluginSet('calendar', 'preferences', { showCompanyRest: value }))
      if (!disposed) showCompanyRest.value = value
    } catch (reason) { if (!disposed) error.value = (reason as Error).message }
    finally { busy.value = false; if (refreshPending) void refresh() }
  }
  watch(months, () => { void refresh() })
  watch(pageActive, active => { if (active) void refresh(); else revision++ })
  onMounted(() => { stopChanged = desktop.onChanged(() => { void refresh() }); void refresh() })
  onUnmounted(() => { disposed = true; revision++; stopChanged?.() })
  return { ready, busy, error, showCompanyRest, counts, dayEvents, refresh, save, toggleCompanyRest }
}
