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
    <div class="plugin-toolbar"><button v-if="!detached" class="text-button" @click="emit('back')"><ArrowLeft :size="15" />返回应用列表</button><span v-else>独立应用窗口</span><button v-if="!detached" class="text-button" @click="detach"><ExternalLink :size="14" />独立窗口</button></div>
    <header class="page-heading"><div><h1>日历</h1><p>看农历、查假期，让每一天心中有数。</p></div><span class="calendar-region"><CalendarDays :size="15" />中国大陆</span></header>
    <p v-if="error" class="calendar-error" role="alert">{{ error }}</p>
    <div class="calendar-layout">
      <section class="calendar-card" aria-label="月历">
        <div class="calendar-controls">
          <label class="calendar-select holiday-select"><span class="calendar-sr">假期筛选</span>
            <select v-model="holiday" aria-label="假期筛选" :disabled="!official" @change="chooseHoliday">
              <option value="">假期</option>
              <option v-for="{ name, period, label } in holidayOptions" :key="name" :value="name" :disabled="!period">{{ label }}</option>
            </select><ChevronDown :size="14" />
          </label>
          <div class="calendar-month-controls">
            <label class="calendar-select"><span class="calendar-sr">年份</span><select v-model.number="year" aria-label="年份" @change="chooseYear"><option v-for="y in years" :key="y" :value="y">{{ y }}年</option></select><ChevronDown :size="14" /></label>
            <button class="month-arrow" aria-label="上个月" :disabled="year === minYear && month === 1" @click="changeMonth(-1)"><ChevronLeft :size="18" /></button>
            <label class="calendar-select month-select"><span class="calendar-sr">月份</span><select v-model.number="month" aria-label="月份" @change="chooseMonth"><option v-for="m in 12" :key="m" :value="m">{{ m }}月</option></select><ChevronDown :size="14" /></label>
            <button class="month-arrow" aria-label="下个月" :disabled="year === maxYear && month === 12" @click="changeMonth(1)"><ChevronRight :size="18" /></button>
          </div>
          <button class="today-button" @click="yearChosen = false; showDate(today)">今天</button>
        </div>
        <div class="company-rest-controls"><label><input type="checkbox" role="switch" aria-label="显示大小周休息标识" :checked="showCompanyRest" :disabled="!ready || scheduleBusy" @change="changeCompanyRest" /><span>显示大小周休息</span></label><small>周六单号双休、双号单休 · 官方调休优先</small></div>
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
        <div class="calendar-legend"><span><i class="legend-rest">休</i>放假</span><span><i class="legend-work">班</i>调休上班</span><span v-if="showCompanyRest"><i class="legend-company">休</i>公司休息</span><span><i class="legend-schedule" />有日程</span><span><i class="legend-today" />今天</span><small>周一为一周起点</small></div>
      </section>
      <div class="calendar-sidebar">
        <div class="calendar-details" aria-live="polite">
          <div class="day-detail-heading">
            <span>{{ day.year }}年{{ day.month }}月{{ day.day }}日 · 星期{{ weekdays[day.weekday] }}</span>
            <span v-if="day.festivals.length || day.term" class="day-festival">{{ [...day.festivals, day.term].filter(Boolean).join(' · ') }}</span>
            <span v-if="day.holiday" class="day-status" :class="day.holiday.kind">{{ periodName(day.holiday.period) }}{{ day.holiday.kind === 'rest' ? '假期' : '调休上班' }}</span>
          </div>
          <p v-if="companyBadge(selected)" class="company-day-note">公司大小周休息 · {{ day.weekday === 5 ? '周六日期为单号，本周双休' : '周日休息' }}</p><div class="day-almanac"><div class="lunar-date"><strong>{{ day.lunarFull }}</strong><small>{{ day.ganzhi }}</small></div><div class="almanac-lines" aria-label="黄历民俗参考"><p :title="folk.yi"><b class="yi">宜</b><span>{{ folk.yi }}</span></p><p :title="folk.ji"><b class="ji">忌</b><span>{{ folk.ji }}</span></p><small>黄历民俗参考</small></div></div>
          <button v-if="upcoming" class="holiday-countdown" @click="choosePeriod(upcoming.period)"><Clock3 :size="14" /><span v-if="upcoming.ongoing">{{ periodName(upcoming.period) }}假期中 · 至 {{ shortDate(upcoming.period.end) }}</span><span v-else>距离 {{ dateParts(upcoming.period.start)[0] }}年{{ periodName(upcoming.period) }}假期还有 <b>{{ upcoming.days }}</b> 天</span><ChevronRight :size="15" /></button>
          <p v-else class="countdown-empty"><Clock3 :size="14" />暂无已收录的后续假期安排</p>
        </div>
        <CalendarAgenda ref="agenda" :date="selected" :events="dayEvents" :ready="ready" :busy="scheduleBusy" :error="scheduleError" @save="updateSchedule" @reload="refreshSchedules" />
        <section class="holiday-panel" aria-label="假期安排">
          <header><h2>{{ scope === 'month' ? `${year}年${month}月` : `${year}年` }}假期安排</h2><div class="holiday-scope" role="group" aria-label="假期范围"><button :aria-pressed="scope === 'month'" :class="{ active: scope === 'month' }" @click="scope = 'month'">本月</button><button :aria-pressed="scope === 'year'" :class="{ active: scope === 'year' }" @click="scope = 'year'">全年</button></div></header>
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
.company-rest-controls { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px 12px; padding: 4px 2px 13px; }.company-rest-controls label { display: flex; align-items: center; gap: 7px; color: #59746f; font-size: 12px; }.company-rest-controls input { appearance: none; position: relative; width: 30px; height: 17px; border: 0; border-radius: 12px; background: #ccd5df; cursor: pointer; transition: background .15s; }.company-rest-controls input::after { content: ''; position: absolute; top: 3px; left: 3px; width: 11px; height: 11px; border-radius: 50%; background: #fff; transition: transform .15s; }.company-rest-controls input:checked { background: #55a28c; }.company-rest-controls input:checked::after { transform: translateX(13px); }.company-rest-controls input:focus-visible { outline: 2px solid #6da995; outline-offset: 3px; }.company-rest-controls input:disabled { opacity: .5; cursor: wait; }.company-rest-controls small { color: #97a3b2; font-size: 10px; }.calendar-day.company-rest-day:not(.selected) { background: #f0f9f4; }.calendar-badge.company-rest { background: #55a28c; }.calendar-legend { flex-wrap: wrap; }.legend-company { display: grid; place-items: center; width: 15px; height: 15px; border-radius: 3px; color: #fff; background: #55a28c; font-size: 10px; }.legend-schedule { width: 5px; height: 5px; border-radius: 50%; background: #8a6bc0; }.schedule-marker { position: absolute; bottom: 1px; right: 3px; display: inline-flex; align-items: center; gap: 2px; font: 9px/1.2 'Segoe UI', sans-serif; color: #8364b6; }.schedule-marker i { width: 4px; height: 4px; border-radius: 50%; background: #9478c3; }.company-day-note { margin: 0 0 9px; font-size: 11px; color: #589781; }

.calendar-page { --cal-blue: #4b64ff; --cal-red: #f23c49; --cal-ink: #24314a; max-width: 1200px; margin: 0 auto; color: var(--cal-ink); }
.calendar-page .page-heading { margin-bottom: 22px; }.calendar-page .page-heading h1 { font-size: 26px; font-weight: 600; letter-spacing: 1px; }.calendar-page .page-heading p { font-size: 13px; }.calendar-region { display: flex; align-items: center; gap: 6px; font-size: 12px; color: #73829a; }
.calendar-layout, .calendar-sidebar {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  align-items: start;
  gap: 18px;
}
.calendar-card { padding: 18px 20px 16px; border: 1px solid #dce6ff; border-radius: 18px; background: linear-gradient(180deg, #edf9ff 0, #fff 100px); box-shadow: 0 4px 24px #657ba008; }
.calendar-controls { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 10px; }.calendar-month-controls { display: flex; align-items: center; gap: 7px; }.calendar-select { position: relative; display: flex; align-items: center; width: 106px; }.calendar-select select { appearance: none; width: 100%; padding: 9px 31px 9px 12px; min-height: 38px; border: 1px solid #d6deea; border-radius: 9px; color: #273954; background: #fff; font: inherit; font-size: 14px; cursor: pointer; }.calendar-select > svg { position: absolute; right: 11px; pointer-events: none; color: #70829f; }.month-select { width: 82px; }.holiday-select { width: 110px; }.calendar-select select:focus-visible { outline: 2px solid var(--cal-blue); outline-offset: 2px; }.month-arrow { display: grid; place-items: center; height: 32px; width: 24px; color: #8b9bb5; border-radius: 5px; }.month-arrow:hover:not(:disabled) { color: var(--cal-blue); background: #ebefff; }.today-button { padding: 9px 23px; min-height: 38px; border: 1px solid #d6deea; border-radius: 9px; background: #fff; color: #33445c; font-size: 14px; }.today-button:hover { border-color: var(--cal-blue); color: var(--cal-blue); }
.calendar-sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }.calendar-weekdays, .calendar-week { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); }.calendar-weekdays { padding: 2px 0 9px; color: #89909c; font-size: 13px; text-align: center; }.calendar-weekdays .weekend { color: var(--cal-red); }.calendar-cell { min-width: 0; display: flex; justify-content: center; padding: 4px 0; }.calendar-day { position: relative; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 3px; width: 72px; height: 64px; max-width: calc(100% - 6px); border: 2px solid transparent; border-radius: 13px; color: #1e2b41; text-align: center; }.day-number { font: 25px/1.1 'Segoe UI', 'PingFang SC', sans-serif; font-variant-numeric: tabular-nums; }.day-label { display: block; max-width: 100%; padding: 0 2px; font-size: 11px; line-height: 1.35; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }.calendar-day.weekend, .calendar-day.rest { color: var(--cal-red); }.calendar-day.rest { background: #fff2f4; }.calendar-day.work { color: #34425a; background: #f1f4f8; }.calendar-day.festival:not(.rest):not(.work):not(.weekend) .day-label { color: #405bb6; }.calendar-day.outside { opacity: .34; }.calendar-day.outside.rest { opacity: .72; }.calendar-day:hover:not(:disabled) { border-color: #d4dcff; background: #f4f6ff; opacity: 1; }.calendar-day.selected { border-color: var(--cal-blue); opacity: 1; background: #f0f3ff; }.calendar-day.is-today:not(.selected) { box-shadow: inset 0 0 0 1px #aebaff; }.calendar-day.holiday-match { box-shadow: inset 0 0 0 1px #ffb7c1; }.calendar-day:focus-visible { outline: 2px solid #7285ff; outline-offset: 2px; }.today-dot { position: absolute; bottom: 3px; width: 3px; height: 3px; border-radius: 50%; background: var(--cal-blue); }.calendar-badge { position: absolute; top: -4px; right: -3px; width: 17px; height: 17px; border-radius: 4px; color: #fff; font-size: 11px; line-height: 17px; }.calendar-badge.rest { background: var(--cal-red); }.calendar-badge.work { background: #66778f; }
.calendar-legend { display: flex; align-items: center; gap: 16px; padding: 11px 5px 13px; color: #8a94a7; font-size: 11px; }.calendar-legend > span { display: flex; align-items: center; gap: 5px; }.calendar-legend i { font-style: normal; }.legend-rest, .legend-work { display: grid; place-items: center; width: 15px; height: 15px; border-radius: 3px; color: #fff; font-size: 10px; }.legend-rest { background: var(--cal-red); }.legend-work { background: #66778f; }.legend-today { width: 5px; height: 5px; border-radius: 50%; background: var(--cal-blue); }.calendar-legend small { margin-left: auto; font-size: 11px; }
.calendar-details { padding: 12px 16px 0; border: 1px solid #e3e7ef; border-radius: 13px; background: #f7f8fc; }.day-detail-heading { display: flex; flex-wrap: wrap; gap: 5px 12px; color: #7d889f; font-size: 11px; line-height: 1.6; margin-bottom: 9px; }.day-status.rest { color: #de5267; }.day-status.work { color: #647890; }.day-festival { color: #586cbe; }.day-almanac { display: flex; align-items: center; gap: 25px; padding-bottom: 10px; }.lunar-date { min-width: 118px; }.lunar-date strong { display: block; font: 600 21px/1.6 'Songti SC', 'STSong', 'SimSun', serif; color: #243853; }.lunar-date small { font: 12px/1.8 'Songti SC', 'SimSun', serif; color: #69768f; }.almanac-lines { min-width: 0; flex: 1; }.almanac-lines p { display: flex; align-items: baseline; gap: 8px; font-size: 12px; line-height: 1.9; }.almanac-lines p > span { min-width: 0; overflow-wrap: anywhere; color: #526079; }.almanac-lines b { flex-shrink: 0; display: grid; place-items: center; width: 16px; height: 16px; line-height: 1; border-radius: 3px; color: #fff; font-weight: 400; font-size: 11px; }.yi { background: #ef6477; }.ji { background: #66758a; }.almanac-lines > small { color: #a2a9b6; font-size: 10px; }.holiday-countdown, .countdown-empty { display: flex; align-items: center; gap: 8px; border-top: 1px solid #e3e6ef; width: 100%; padding: 11px 0; font-size: 12px; line-height: 1.5; text-align: left; color: #536888; }.holiday-countdown > svg:last-child { margin-left: auto; }.holiday-countdown b { font-weight: 500; color: var(--cal-blue); }.holiday-countdown:hover { color: var(--cal-blue); }
.holiday-panel { border: 1px solid #e3e7ef; border-radius: 13px; background: #fff; overflow: hidden; }.holiday-panel > header { padding: 14px 17px; display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; border-bottom: 1px solid #edf0f5; gap: 10px; }.holiday-panel h2 { font-size: 14px; font-weight: 500; }.holiday-scope { display: flex; gap: 2px; padding: 3px; border-radius: 7px; background: #f3f5fa; }.holiday-scope button { padding: 4px 11px; border-radius: 5px; color: #8b94a7; font-size: 11px; }.holiday-scope .active { background: #fff; color: #4f65c2; box-shadow: 0 1px 3px #516a9310; }.holiday-list { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); }.holiday-entry { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 16px 18px; text-align: left; border-bottom: 1px solid #f0f2f6; }.holiday-entry:nth-child(odd) { border-right: 1px solid #f0f2f6; }.holiday-entry:hover { background: #f8faff; }.holiday-entry > svg { color: #a2adc2; }.holiday-entry-main { display: flex; flex-direction: column; gap: 7px; }.holiday-entry strong { font-size: 13px; font-weight: 500; }.holiday-entry-main > span { font-size: 12px; color: #7b879c; display: flex; flex-wrap: wrap; gap: 8px; }.holiday-entry b { background: #fff0f2; color: #df6377; border-radius: 4px; padding: 1px 5px; font-size: 10px; font-weight: 400; }.holiday-entry small { font-size: 11px; line-height: 1.6; color: #939eaf; }.holiday-empty { display: flex; align-items: center; justify-content: center; gap: 8px; flex-wrap: wrap; padding: 24px 18px; font-size: 12px; line-height: 1.8; color: #8a95a7; }.holiday-empty button { color: #5c70c2; display: inline-flex; align-items: center; }.holiday-source { padding: 13px 17px; color: #97a0b0; font-size: 11px; line-height: 1.9; background: #fbfcfe; }.holiday-source summary { cursor: pointer; }.holiday-source p { padding-top: 7px; }.source-url { overflow-wrap: anywhere; user-select: text; font-family: Consolas, monospace; }.calendar-error { font-size: 13px; color: #b34a45; padding-bottom: 12px; }
@media (min-width: 780px) {
  .calendar-layout { grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); }
  .day-almanac { flex-direction: column; align-items: stretch; gap: 8px; }
  .holiday-list { grid-template-columns: minmax(0, 1fr); }
  .holiday-entry:nth-child(odd) { border-right: 0; }
}
@media (max-width: 620px), (min-width: 780px) and (max-width: 900px) {
  .calendar-controls { gap: 6px; }
  .calendar-select { width: 94px; }
  .holiday-select { width: 92px; }
  .month-select { width: 73px; }
  .calendar-month-controls { gap: 2px; }
  .today-button { padding-inline: 13px; }
}
@media (max-width: 620px) { .calendar-card { padding: 14px 10px 10px; }.calendar-day { height: 60px; }.calendar-legend { gap: 12px; }.calendar-legend small { display: none; }.day-almanac { gap: 14px; }.lunar-date { min-width: 95px; }.lunar-date strong { font-size: 19px; }.holiday-list { grid-template-columns: 1fr; }.holiday-entry:nth-child(odd) { border-right: 0; }.calendar-region { display: none; } }
@media (max-width: 400px) { .calendar-month-controls { order: -1; flex: 1; }.calendar-controls { column-gap: 6px; }.holiday-select { order: 2; width: 100%; }.calendar-day { height: 54px; }.day-number { font-size: 22px; }.day-label { font-size: 10px; } }
</style>
