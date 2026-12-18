<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import { useActiveInterval } from '../../sdk/page-activity'
import { ArrowLeft, CalendarDays, ChevronDown, ChevronLeft, ChevronRight, Clock3, ExternalLink, Info } from '@lucide/vue'
import { desktop, unwrap } from '../../sdk/desktop'
import { almanac, calendarDay, dateKey, dateParts, maxYear, minYear, monthGrid, monthHolidays, monthLength, nextHoliday, periodDays, periodName, periodRange, shiftDays, shortDate, todayKey, weekdays } from '../calendar'
import { holidayNames, holidayYears } from '../calendar-holidays'
import type { HolidayName, HolidayPeriod } from '../calendar-holidays'
import type { CalendarSchedule } from '../../../src/shared/types'
import { companyRestDay } from '../calendar'
import { useCalendarSchedules } from '../use-calendar-schedules'
import CalendarAgenda from './CalendarAgenda.vue'

defineProps<{ detached?: boolean }>()
const emit = defineEmits<{ back: [] }>()
const today = ref(todayKey()), selected = ref(today.value)
const year = ref(dateParts(today.value)[0]), month = ref(dateParts(today.value)[1])
const yearChosen = ref(false)
const holiday = ref<HolidayName | ''>(''), scope = ref<'month' | 'year'>('month')
const error = ref(''), grid = ref<HTMLElement>()
const years = Array.from({ length: maxYear - minYear + 1 }, (_, i) => minYear + i)
const weeks = computed(() => monthGrid(year.value, month.value))
const visibleMonths = computed(() => [...new Set(weeks.value.flat().map(cell => cell.key.slice(0, 7)))])
const agenda = ref<InstanceType<typeof CalendarAgenda>>()
const { ready, busy: scheduleBusy, error: scheduleError, showCompanyRest, counts, dayEvents, refresh: refreshSchedules, save: saveSchedule, toggleCompanyRest } = useCalendarSchedules(visibleMonths, selected)
const day = computed(() => calendarDay(selected.value))
const folk = computed(() => almanac(selected.value))
const official = computed(() => holidayYears[year.value])
const periods = computed(() => scope.value === 'month' ? monthHolidays(year.value, month.value, holiday.value)
  : (official.value?.periods ?? []).filter(period => !holiday.value || period.names.includes(holiday.value)))
const upcoming = computed(() => nextHoliday(today.value))
const holidayOptions = computed(() => holidayNames.map(name => {
  const inYear = official.value?.periods.find(period => period.names.includes(name))
  const auto = !yearChosen.value && year.value === dateParts(today.value)[0]
  const period = auto ? nextHoliday(today.value, name)?.period ?? inYear : inYear
  const targetYear = period && dateParts(period.start)[0]
  return { name, period, label: targetYear && targetYear !== year.value ? `${name} ${targetYear}` : name }
}))

function showDate(key: string, keepHoliday = false): void {
  const [y, m] = dateParts(key)
  if (y < minYear || y > maxYear) return
  selected.value = key; year.value = y; month.value = m
  if (!keepHoliday) holiday.value = ''
}
function changeMonth(delta: number): void {
  const date = new Date(Date.UTC(year.value, month.value - 1 + delta, 1))
  const y = date.getUTCFullYear(), m = date.getUTCMonth() + 1
  showDate(dateKey(y, m, Math.min(day.value.day, monthLength(y, m))))
}
function chooseYear(): void {
  yearChosen.value = true
  if (holidayOptions.value.some(option => option.name === holiday.value && option.period)) { chooseHoliday(); return }
  showDate(dateKey(year.value, month.value, Math.min(day.value.day, monthLength(year.value, month.value))))
}
function chooseMonth(): void { showDate(dateKey(year.value, month.value, Math.min(day.value.day, monthLength(year.value, month.value)))) }
function chooseHoliday(): void {
  const period = holidayOptions.value.find(option => option.name === holiday.value)?.period
  if (period) showDate(period.start, true)
}
function choosePeriod(period: HolidayPeriod): void {
  yearChosen.value = true
  holiday.value = period.names[0]
  showDate(period.start, true)
}
function dayTitle(key: string): string {
  const info = calendarDay(key)
  return `${info.year}年${info.month}月${info.day}日 星期${weekdays[info.weekday]}，农历${info.lunarFull}${info.festivals.length ? `，${info.festivals.join('、')}` : ''}${info.term ? `，${info.term}` : ''}${info.holiday ? `，${periodName(info.holiday.period)}${info.holiday.kind === 'rest' ? '放假' : '调休上班'}` : ''}${key === today.value ? '，今天' : ''}`
}
function companyBadge(key: string): boolean { return showCompanyRest.value && !calendarDay(key).holiday && companyRestDay(key) }
function scheduleTitle(key: string): string {
  return `${dayTitle(key)}${companyBadge(key) ? '，公司大小周休息' : ''}${counts.value[key] ? `，${counts.value[key]}项日程` : ''}`
}
async function selectDay(key: string, keepHoliday: boolean): Promise<void> {
  showDate(key, keepHoliday)
  await nextTick(); agenda.value?.openDate()
}
async function updateSchedule(expected: CalendarSchedule | null, event: CalendarSchedule | null): Promise<void> {
  const date = (event ?? expected)!.date
  if (await saveSchedule(expected, event) && selected.value === date) agenda.value?.finish()
}
async function changeCompanyRest(event: Event): Promise<void> {
  const checkbox = event.target as HTMLInputElement
  await toggleCompanyRest(checkbox.checked)
  checkbox.checked = showCompanyRest.value
}
async function moveFocus(event: KeyboardEvent, key: string): Promise<void> {
  const info = calendarDay(key)
  const delta: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7, Home: -info.weekday, End: 6 - info.weekday }
  if (event.key in delta) { event.preventDefault(); showDate(shiftDays(key, delta[event.key])) }
  else if (event.key === 'PageUp' || event.key === 'PageDown') { event.preventDefault(); changeMonth(event.key === 'PageUp' ? -1 : 1) }
  else return
  await nextTick()
  grid.value?.querySelector<HTMLButtonElement>(`[data-date="${selected.value}"]`)?.focus()
}
async function detach(): Promise<void> {
  try { unwrap(await desktop.openPlugin('calendar')); error.value = '' } catch (reason) { error.value = (reason as Error).message }
}
useActiveInterval(() => {
    const current = todayKey(), previous = today.value
    today.value = current
    if (selected.value === previous && current !== previous) showDate(current)
}, 30_000)
</script>

<template>
  <section class="plugin-page calendar-page" aria-label="日历插件">
    <div v-if="!detached" class="plugin-toolbar"><button class="text-button" @click="emit('back')"><ArrowLeft :size="15" />返回应用列表</button><button class="text-button" @click="detach"><ExternalLink :size="14" />独立窗口</button></div>
    <header class="page-heading"><div><h1>日历</h1></div><span class="badge badge-accent"><CalendarDays :size="15" />中国大陆</span></header>
    <p v-if="error" class="inline-message error" role="alert">{{ error }}</p>
    <div class="calendar-layout">
      <section class="calendar-card" aria-label="月历">
        <div class="calendar-controls">
          <label class="field calendar-select holiday-select"><span class="calendar-sr">假期筛选</span>
            <select v-model="holiday" aria-label="假期筛选" :disabled="!official" @change="chooseHoliday">
              <option value="">假期</option>
              <option v-for="{ name, period, label } in holidayOptions" :key="name" :value="name" :disabled="!period">{{ label }}</option>
            </select><ChevronDown :size="14" />
          </label>
          <div class="calendar-month-controls">
            <label class="field calendar-select"><span class="calendar-sr">年份</span><select v-model.number="year" aria-label="年份" @change="chooseYear"><option v-for="y in years" :key="y" :value="y">{{ y }}年</option></select><ChevronDown :size="14" /></label>
            <button class="icon-button" aria-label="上个月" :disabled="year === minYear && month === 1" @click="changeMonth(-1)"><ChevronLeft :size="18" /></button>
            <label class="field calendar-select month-select"><span class="calendar-sr">月份</span><select v-model.number="month" aria-label="月份" @change="chooseMonth"><option v-for="m in 12" :key="m" :value="m">{{ m }}月</option></select><ChevronDown :size="14" /></label>
            <button class="icon-button" aria-label="下个月" :disabled="year === maxYear && month === 12" @click="changeMonth(1)"><ChevronRight :size="18" /></button>
          </div>
          <button class="button soft" @click="yearChosen = false; showDate(today)">今天</button>
        </div>
        <div class="company-rest-controls"><label><input class="switch" type="checkbox" role="switch" aria-label="显示大小周休息标识" :checked="showCompanyRest" :disabled="!ready || scheduleBusy" @change="changeCompanyRest" /><span>显示大小周休息</span></label></div>
        <div ref="grid" class="calendar-grid" role="grid" :aria-label="`${year}年${month}月日历`">
          <div class="calendar-weekdays" role="row"><span v-for="(label, index) in weekdays" :key="label" role="columnheader" :class="{ weekend: index > 4 }">{{ label }}</span></div>
          <div v-for="(week, index) in weeks" :key="index" class="calendar-week" role="row">
            <div v-for="cell in week" :key="cell.key" role="gridcell" :aria-selected="selected === cell.key" class="calendar-cell">
              <button class="calendar-day" :class="{ outside: cell.month !== month, weekend: cell.weekday > 4, rest: cell.holiday?.kind === 'rest', work: cell.holiday?.kind === 'work', selected: selected === cell.key, 'is-today': today === cell.key, 'company-rest-day': companyBadge(cell.key), 'has-schedules': counts[cell.key], festival: cell.festivals.length || cell.term, 'holiday-match': holiday && cell.holiday?.period.names.includes(holiday) }" :disabled="cell.year < minYear || cell.year > maxYear" :data-date="cell.key" :tabindex="selected === cell.key ? 0 : -1" :aria-label="scheduleTitle(cell.key)" :aria-current="cell.key === today ? 'date' : undefined" :title="scheduleTitle(cell.key)" @click="selectDay(cell.key, Boolean(holiday && cell.holiday?.period.names.includes(holiday)))" @keydown="moveFocus($event, cell.key)">
                <span v-if="cell.holiday" class="calendar-badge" :class="cell.holiday.kind">{{ cell.holiday.kind === 'rest' ? '休' : '班' }}</span>
                <span v-else-if="companyBadge(cell.key)" class="calendar-badge company-rest" title="公司大小周休息">休</span>
                <span class="day-number">{{ cell.day }}</span><span class="day-label">{{ cell.label }}</span><span v-if="counts[cell.key]" class="schedule-marker" aria-hidden="true"><i />{{ counts[cell.key] > 9 ? '9+' : counts[cell.key] }}</span><i v-if="cell.key === today" class="today-dot" aria-hidden="true" />
              </button>
            </div>
          </div>
        </div>
        <div class="calendar-legend"><span><i class="legend-rest">休</i>放假</span><span><i class="legend-work">班</i>调休上班</span><span v-if="showCompanyRest"><i class="legend-company">休</i>公司休息</span><span><i class="legend-schedule" />有日程</span><span><i class="legend-today" />今天</span></div>
      </section>
      <div class="calendar-sidebar">
        <div class="calendar-details card card-pad" aria-live="polite">
          <div class="day-detail-heading">
            <span>{{ day.year }}年{{ day.month }}月{{ day.day }}日 · 星期{{ weekdays[day.weekday] }}</span>
            <span v-if="day.festivals.length || day.term" class="day-festival badge badge-accent">{{ [...day.festivals, day.term].filter(Boolean).join(' · ') }}</span>
            <span v-if="day.holiday" class="day-status badge" :class="day.holiday.kind">{{ periodName(day.holiday.period) }}{{ day.holiday.kind === 'rest' ? '假期' : '调休上班' }}</span>
          </div>
          <p v-if="companyBadge(selected)" class="company-day-note">公司大小周休息 · {{ day.weekday === 5 ? '周六日期为单号，本周双休' : '周日休息' }}</p><div class="day-almanac"><div class="lunar-date"><strong>{{ day.lunarFull }}</strong><small>{{ day.ganzhi }}</small></div><div class="almanac-lines" aria-label="黄历民俗参考"><p :title="folk.yi"><b class="yi">宜</b><span>{{ folk.yi }}</span></p><p :title="folk.ji"><b class="ji">忌</b><span>{{ folk.ji }}</span></p></div></div>
          <button v-if="upcoming" class="holiday-countdown" @click="choosePeriod(upcoming.period)"><Clock3 :size="14" /><span v-if="upcoming.ongoing">{{ periodName(upcoming.period) }}假期中 · 至 {{ shortDate(upcoming.period.end) }}</span><span v-else>距离 {{ dateParts(upcoming.period.start)[0] }}年{{ periodName(upcoming.period) }}假期还有 <b>{{ upcoming.days }}</b> 天</span><ChevronRight :size="15" /></button>
          <p v-else class="countdown-empty"><Clock3 :size="14" />暂无已收录的后续假期安排</p>
        </div>
        <CalendarAgenda ref="agenda" :date="selected" :events="dayEvents" :ready="ready" :busy="scheduleBusy" :error="scheduleError" @save="updateSchedule" @reload="refreshSchedules" />
        <section class="holiday-panel card card-pad" aria-label="假期安排">
          <header><h2>{{ scope === 'month' ? `${year}年${month}月` : `${year}年` }}假期安排</h2><div class="segmented holiday-scope" role="group" aria-label="假期范围"><button :aria-pressed="scope === 'month'" :class="{ active: scope === 'month' }" @click="scope = 'month'">本月</button><button :aria-pressed="scope === 'year'" :class="{ active: scope === 'year' }" @click="scope = 'year'">全年</button></div></header>
          <div v-if="periods.length" class="holiday-list"><button v-for="period in periods" :key="period.start" class="holiday-entry" @click="choosePeriod(period)"><span class="holiday-entry-main"><strong>{{ periodName(period) }}</strong><span>{{ periodRange(period) }}<b>{{ periodDays(period) }}天</b></span><small>{{ period.workdays.length ? `调休上班：${period.workdays.map(shortDate).join('、')}` : '无需调休上班' }}</small></span><ChevronRight :size="17" /></button></div>
          <p v-else-if="official" class="holiday-empty">{{ holiday ? '本月没有该假期的放假或调休安排。' : '本月没有法定节假日放假或调休安排。' }}<button v-if="scope === 'month'" @click="scope = 'year'">查看全年假期<ChevronRight :size="13" /></button></p>
          <p v-else class="holiday-empty"><Info :size="16" />{{ year }}年的官方放假调休安排尚未收录，暂不标注“休／班”。农历、节日与节气可正常查看。</p>
          <details class="holiday-source"><summary>{{ official ? `放假调休依据：国务院办公厅 ${official.document}` : '已收录官方安排：2025—2027年' }}</summary><p>“休”包含法定假日、调休与连休日期，“班”为指定的调休上班日。普通周末与节日名称不等同于法定放假。数据内置，可离线查看。</p><p v-if="official" class="source-url">{{ official.source }}</p></details>
        </section>
      </div>
    </div>
  </section>
</template>

<style scoped>
.calendar-layout { display: grid; grid-template-columns: minmax(0, 1.45fr) minmax(300px, 1fr); gap: 18px; align-items: start; }
.calendar-card { background: var(--bg-surface); border: 1px solid var(--border); border-radius: 16px; padding: 18px 20px; box-shadow: var(--shadow-xs); }
.calendar-controls { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; margin-bottom: 12px; }
.calendar-weekdays { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); text-align: center; font-size: 12px; font-weight: 600; color: var(--text-muted); padding: 6px 0 8px; }
.calendar-weekdays .weekend { color: var(--rose); }
.calendar-week { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 5px; }
.calendar-day {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  height: 62px;
  border-radius: 11px;
  border: 1.5px solid transparent;
  background: transparent;
  color: var(--text-primary);
  transition: all 130ms var(--ease);
}
.calendar-day:hover { background: var(--bg-subtle); border-color: var(--border-strong); }
.calendar-day.outside { opacity: 0.35; }
.calendar-day.weekend .day-number, .calendar-day.rest .day-number { color: var(--rose); }
.calendar-day.rest { background: var(--rose-soft); }
.calendar-day.work { background: var(--bg-subtle); }
.calendar-day.company-rest-day:not(.selected) { background: var(--emerald-soft); }
.calendar-day.is-today:not(.selected) { border-color: var(--accent-border); background: var(--accent-soft); }
.calendar-day.selected {
  background: var(--accent);
  border-color: var(--accent);
  color: var(--accent-fg);
  box-shadow: 0 4px 12px rgba(13, 148, 136, 0.3);
}
.calendar-day.selected .day-number, .calendar-day.selected .day-label { color: var(--accent-fg) !important; }
.calendar-day .day-number { font-size: 18px; font-weight: 650; line-height: 1.15; font-variant-numeric: tabular-nums; }
.calendar-day .day-label { font-size: 10.5px; color: var(--text-muted); max-width: 92%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.calendar-day.festival .day-label { color: var(--accent); font-weight: 600; }
.calendar-badge {
  position: absolute;
  top: 4px;
  right: 4px;
  width: 16px;
  height: 16px;
  border-radius: 5px;
  font-size: 10px;
  font-weight: 700;
  display: grid;
  place-items: center;
  color: #fff;
}
.calendar-badge.rest { background: var(--rose); }
.calendar-badge.work { background: #64748b; }
.calendar-badge.company-rest { background: var(--emerald); }
.schedule-marker {
  position: absolute;
  bottom: 4px;
  right: 6px;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  font-size: 9.5px;
  font-weight: 700;
  color: var(--purple);
}
.calendar-day.selected .schedule-marker { color: var(--accent-fg); }
.calendar-legend { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; margin-top: 14px; padding-top: 12px; border-top: 1px solid var(--border-subtle); font-size: 11.5px; color: var(--text-muted); }
.day-almanac { display: grid; gap: 10px; padding: 14px 0; border-bottom: 1px solid var(--border-subtle); }
.lunar-date strong { display: block; font-family: var(--font-serif); font-size: 20px; font-weight: 700; }
.lunar-date small { font-family: var(--font-serif); font-size: 12px; color: var(--text-muted); }
.almanac-lines p { display: flex; align-items: baseline; gap: 7px; font-size: 12px; color: var(--text-secondary); margin-bottom: 4px; }
.almanac-lines b { width: 18px; height: 18px; border-radius: 5px; display: grid; place-items: center; font-size: 11px; font-weight: 700; color: #fff; flex-shrink: 0; }
.almanac-lines b.yi { background: var(--emerald); }
.almanac-lines b.ji { background: var(--rose); }

.calendar-page { max-width: 1180px; }
.calendar-sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
.calendar-select { position: relative; }
.calendar-select select { appearance: none; padding-right: 28px; }
.calendar-select svg { position: absolute; right: 9px; top: 11px; pointer-events: none; }
.calendar-month-controls, .company-rest-controls label, .calendar-legend span, .holiday-countdown, .countdown-empty { display: flex; align-items: center; gap: 5px; }
.company-rest-controls { display: flex; margin-bottom: 10px; font-size: 12px; color: var(--text-secondary); }
.calendar-week { margin-top: 5px; }
.calendar-day { width: 100%; }
.calendar-day.holiday-match:not(.selected) { border-color: var(--rose); }
.calendar-day.selected { opacity: 1; }
.today-dot, .schedule-marker i, .legend-schedule, .legend-today { width: 6px; height: 6px; border-radius: 50%; background: var(--purple); }
.today-dot { position: absolute; top: 6px; left: 6px; background: var(--accent); }
.selected .today-dot, .selected .schedule-marker i { background: var(--accent-fg); }
.legend-today { background: var(--accent); }
.calendar-legend i { border-radius: 4px; font: 11px/16px var(--font-sans); color: #fff; text-align: center; }
.legend-rest, .legend-work, .legend-company { width: 16px; }
.legend-rest { background: var(--rose); }
.legend-work { background: #64748b; }
.legend-company { background: var(--emerald); }
.calendar-sidebar { display: grid; grid-template-columns: minmax(0,1fr); gap: 14px; }
.day-detail-heading, .holiday-panel header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px; font-weight: 600; }
.day-status.rest { background: var(--rose-soft); color: var(--rose); }
.company-day-note { margin-top: 6px; font-size: 12px; color: var(--emerald); }
.lunar-date strong { display: inline; margin-right: 8px; }
.holiday-countdown, .countdown-empty { width: 100%; margin-top: 12px; padding: 9px; border-radius: 9px; background: var(--accent-soft); color: var(--accent-hover); font-size: 12px; }
.holiday-countdown span { flex: 1; text-align: left; }
.holiday-countdown b { font-size: 17px; }
.holiday-scope button { padding: 3px 9px; }
.holiday-entry { display: flex; width: 100%; align-items: center; justify-content: space-between; padding: 10px 0; text-align: left; }
.holiday-entry:hover, .holiday-empty button, .holiday-entry-main b { color: var(--accent); }
.holiday-entry-main { display: grid; gap: 3px; font-size: 13px; }
.holiday-entry-main b { margin-left: 8px; }
.holiday-entry-main small, .holiday-source, .holiday-empty { color: var(--text-muted); font-size: 12px; overflow-wrap: anywhere; }
.holiday-empty { padding: 14px 0; }
.holiday-empty button, .holiday-empty svg { display: inline-flex; vertical-align: middle; }
.holiday-source, .holiday-entry + .holiday-entry { border-top: 1px solid var(--border-subtle); padding-top: 10px; }
.holiday-source p { margin-top: 8px; }
@media (max-width: 900px) { .calendar-layout { grid-template-columns: minmax(0, 1fr); } }
@media (max-width: 530px) {
  .calendar-card { padding: 10px; }
  .calendar-week { gap: 2px; }
  .calendar-month-controls { order: 1; width: 100%; justify-content: center; }
  .calendar-badge { top: 0; right: 0; width: 13px; height: 13px; }
  .schedule-marker { bottom: -2px; right: 1px; }
  .calendar-day .day-number { font-size: 16px; }
  .calendar-day .day-label { font-size: 10px; }
}
</style>
