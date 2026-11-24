<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { CalendarPlus, Clock3, Pencil, Plus, RefreshCw, Trash2 } from '@lucide/vue'
import type { CalendarSchedule } from '../../../src/shared/types'
import { dateParts } from '../calendar'

const props = defineProps<{ date: string; events: CalendarSchedule[]; ready: boolean; busy: boolean; error: string }>()
const emit = defineEmits<{
  save: [expected: CalendarSchedule | null, event: CalendarSchedule | null]
  reload: []
}>()
const visible = ref(false), editing = ref<CalendarSchedule | null>(null), deleting = ref('')
const allDay = ref(true), formError = ref('')
const draft = reactive({ title: '', time: '09:00', endTime: '', notes: '' })
const dateLabel = computed(() => { const [y, m, d] = dateParts(props.date); return `${y}年${m}月${d}日` })
function finish(): void { visible.value = false; editing.value = null; deleting.value = ''; formError.value = '' }
function add(): void {
  finish(); Object.assign(draft, { title: '', time: '09:00', endTime: '', notes: '' }); allDay.value = true; visible.value = true
}
function edit(event: CalendarSchedule): void {
  finish(); editing.value = { ...event }; Object.assign(draft, event); allDay.value = !event.time; visible.value = true
}
function openDate(): void { finish(); if (!props.events.length) add() }
function submit(): void {
  if (!draft.title.trim()) { formError.value = '请填写日程标题'; return }
  if (!allDay.value && (!draft.time || draft.endTime && draft.endTime <= draft.time)) { formError.value = '请填写开始时间，结束时间需晚于开始时间'; return }
  formError.value = ''
  emit('save', editing.value, {
    id: editing.value?.id ?? crypto.randomUUID(), date: props.date, title: draft.title.trim(),
    time: allDay.value ? '' : draft.time, endTime: allDay.value ? '' : draft.endTime, notes: draft.notes.trim(),
  })
}
watch(() => props.date, finish)
defineExpose({ finish, openDate })
</script>

<template>
  <section class="calendar-agenda" aria-label="当天日程">
    <header class="agenda-heading"><div><span class="agenda-eyebrow">当天日程</span><h2>{{ dateLabel }}<small>{{ events.length }} 项</small></h2></div><button class="agenda-add" :disabled="!ready || busy" @click="add"><Plus :size="15" />添加日程</button></header>
    <div v-if="error" class="agenda-error" role="alert">{{ error }}<button :disabled="busy" @click="emit('reload')"><RefreshCw :size="13" />重新载入</button></div>
    <p v-if="!ready && !error" class="agenda-empty">正在加载日程…</p>
    <div v-if="events.length" class="agenda-list">
      <article v-for="event in events" :key="event.id" class="agenda-event">
        <div class="agenda-time"><Clock3 :size="13" />{{ event.time ? `${event.time}${event.endTime ? '–' + event.endTime : ''}` : '全天' }}</div>
        <div class="agenda-event-body"><h3>{{ event.title }}</h3><p v-if="event.notes">{{ event.notes }}</p></div>
        <div class="agenda-actions"><template v-if="deleting === event.id"><span>删除此日程？</span><button :disabled="busy || !ready" @click="emit('save', event, null)">确认删除</button><button :disabled="busy" @click="deleting = ''">取消</button></template><template v-else><button :disabled="busy || !ready" :aria-label="`编辑日程：${event.title}`" @click="edit(event)"><Pencil :size="14" /></button><button :disabled="busy || !ready" :aria-label="`删除日程：${event.title}`" @click="deleting = event.id"><Trash2 :size="14" /></button></template></div>
      </article>
    </div>
    <p v-else-if="ready && !visible" class="agenda-empty"><CalendarPlus :size="18" />这一天还没有日程，点击「添加日程」开始安排。</p>
    <form v-if="visible" class="agenda-form" aria-label="日程编辑" @submit.prevent="submit">
      <div class="agenda-form-heading">{{ editing ? '编辑日程' : '新建日程' }}<span>{{ dateLabel }}</span></div>
      <label class="field"><span>日程标题 <b>*</b></span><input v-model="draft.title" aria-label="日程标题" maxlength="120" placeholder="例如：项目例会、预约体检" required :disabled="busy" /></label>
      <div class="agenda-time-fields"><label class="agenda-all-day"><input v-model="allDay" type="checkbox" :disabled="busy" />全天</label><template v-if="!allDay"><label class="field"><span>开始时间</span><input v-model="draft.time" aria-label="开始时间" type="time" required :disabled="busy" /></label><label class="field"><span>结束时间（可选）</span><input v-model="draft.endTime" aria-label="结束时间" type="time" :disabled="busy" /></label></template></div>
      <label class="field"><span>备注（可选）</span><textarea v-model="draft.notes" aria-label="日程备注" rows="3" maxlength="2000" placeholder="地点、准备事项或其他补充信息" :disabled="busy" /></label>
      <p v-if="formError" class="agenda-error" role="alert">{{ formError }}</p>
      <div class="agenda-form-actions"><span>保存后会在日期上显示标记</span><button type="button" class="agenda-cancel" :disabled="busy" @click="finish">取消</button><button type="submit" class="agenda-save" :disabled="busy || !ready">{{ busy ? '保存中…' : '保存日程' }}</button></div>
    </form>
  </section>
</template>

<style scoped>
.calendar-agenda { margin-top: 18px; border: 1px solid #e0e6f0; border-radius: 13px; background: #fff; overflow: hidden; }.agenda-heading { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 17px 18px; }.agenda-eyebrow { font-size: 11px; color: #8d99ae; }.agenda-heading h2 { display: flex; align-items: center; gap: 10px; margin-top: 5px; color: #30425e; font-size: 15px; font-weight: 500; }.agenda-heading small { font-size: 10px; padding: 2px 7px; border-radius: 9px; background: #eef2fd; color: #6376b6; }.agenda-add { display: flex; align-items: center; gap: 4px; border: 1px solid #dce4fc; padding: 7px 10px; border-radius: 7px; background: #f3f6ff; color: #536bd2; font-size: 12px; }.agenda-empty { display: flex; align-items: center; gap: 9px; margin: 0 18px; padding: 20px 0 25px; border-top: 1px dashed #e4e9f2; color: #93a0b5; font-size: 12px; }.agenda-event { display: flex; align-items: flex-start; flex-wrap: wrap; gap: 10px 15px; padding: 15px 18px; border-top: 1px solid #edf0f6; }.agenda-time { display: flex; align-items: center; gap: 5px; min-width: 78px; padding-top: 3px; color: #7889a8; font-size: 11px; font-variant-numeric: tabular-nums; }.agenda-event-body { flex: 1; min-width: 120px; overflow-wrap: anywhere; }.agenda-event h3 { color: #334664; font-size: 13px; font-weight: 500; line-height: 1.6; }.agenda-event p { margin-top: 5px; color: #8794a9; font-size: 12px; line-height: 1.7; white-space: pre-wrap; }.agenda-actions { display: flex; align-items: center; gap: 5px; color: #a1adc0; font-size: 11px; }.agenda-actions button { display: inline-flex; padding: 5px; border-radius: 4px; color: #7b8aaa; }.agenda-actions button:hover { background: #eef2fa; color: #4964ca; }.agenda-actions span { color: #b56b63; }.agenda-form { padding: 17px 18px; background: #f8faff; border-top: 1px solid #e5ebf6; }.agenda-form-heading { display: flex; align-items: center; justify-content: space-between; font-size: 13px; color: #4a5e82; margin-bottom: 16px; }.agenda-form-heading span { font-size: 11px; color: #99a5b9; }.agenda-form .field { margin-bottom: 14px; }.agenda-form .field > span { font-size: 12px; }.agenda-form .field b { color: #d17c78; font-weight: normal; }.agenda-form textarea { resize: vertical; min-height: 70px; }.agenda-time-fields { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; }.agenda-time-fields .field { flex: 1; min-width: 125px; }.agenda-all-day { display: flex; align-items: center; gap: 6px; min-width: 70px; color: #6b7c98; font-size: 12px; }.agenda-all-day input { accent-color: #5770d9; }.agenda-form-actions { display: flex; align-items: center; gap: 8px; }.agenda-form-actions > span { flex: 1; color: #9aa7bc; font-size: 11px; }.agenda-save, .agenda-cancel { padding: 8px 13px; border-radius: 6px; font-size: 12px; }.agenda-save { color: #fff; background: #536ddb; }.agenda-cancel { color: #8593ad; border: 1px solid #dfe5ef; background: #fff; }.agenda-error { padding: 10px 18px; background: #fff7f5; color: #b16d61; font-size: 12px; line-height: 1.7; }.agenda-error button { display: inline-flex; align-items: center; gap: 4px; margin-left: 10px; color: #98786b; }button:disabled { opacity: .45; cursor: not-allowed; }
@media (max-width: 520px) { .agenda-form-actions > span { display: none; }.agenda-form-actions { justify-content: flex-end; }.agenda-time { min-width: 65px; }.agenda-heading { padding: 14px; } }
</style>
