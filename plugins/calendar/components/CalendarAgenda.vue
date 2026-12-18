<script setup lang="ts">
import { submitInSandbox } from '../../sdk/submit'
import { computed, reactive, ref, watch } from 'vue'
import { CalendarPlus, Clock3, Pencil, Plus, RefreshCw, Trash2 } from '@lucide/vue'
import type { CalendarSchedule } from '../../../src/shared/types'
import UiSwitch from '../../sdk/components/UiSwitch.vue'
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
  <section class="calendar-agenda card card-pad" aria-label="当天日程">
    <header class="agenda-heading"><div><span class="agenda-eyebrow">当天日程</span><h2>{{ dateLabel }}<small>{{ events.length }} 项</small></h2></div><button class="button soft sm" :disabled="!ready || busy" @click="add"><Plus :size="15" />添加日程</button></header>
    <div v-if="error" class="inline-message error" role="alert">{{ error }}<button class="text-button" :disabled="busy" @click="emit('reload')"><RefreshCw :size="13" />重新载入</button></div>
    <p v-if="!ready && !error" class="agenda-empty">正在加载日程…</p>
    <div v-if="events.length" class="agenda-list">
      <article v-for="event in events" :key="event.id" class="agenda-event">
        <div class="agenda-time"><Clock3 :size="13" />{{ event.time ? `${event.time}${event.endTime ? '–' + event.endTime : ''}` : '全天' }}</div>
        <div class="agenda-event-body"><h3>{{ event.title }}</h3><p v-if="event.notes">{{ event.notes }}</p></div>
        <div class="agenda-actions"><template v-if="deleting === event.id"><span>删除此日程？</span><button class="button danger sm" :disabled="busy || !ready" @click="emit('save', event, null)">确认删除</button><button class="button secondary sm" :disabled="busy" @click="deleting = ''">取消</button></template><template v-else><button class="icon-button sm" :disabled="busy || !ready" :aria-label="`编辑日程：${event.title}`" @click="edit(event)"><Pencil :size="14" /></button><button class="icon-button sm" :disabled="busy || !ready" :aria-label="`删除日程：${event.title}`" @click="deleting = event.id"><Trash2 :size="14" /></button></template></div>
      </article>
    </div>
    <p v-else-if="ready && !visible" class="agenda-empty"><CalendarPlus :size="18" />当天暂无日程</p>
    <form v-if="visible" class="agenda-form" aria-label="日程编辑" @submit.prevent="submit">
      <div class="agenda-form-heading">{{ editing ? '编辑日程' : '新建日程' }}<span>{{ dateLabel }}</span></div>
      <label class="field"><span>日程标题 <b>*</b></span><input v-model="draft.title" aria-label="日程标题" maxlength="120" placeholder="例如：项目例会、预约体检" required :disabled="busy" /></label>
      <div class="agenda-time-fields"><label class="agenda-all-day"><UiSwitch v-model="allDay" :disabled="busy" />全天</label><template v-if="!allDay"><label class="field"><span>开始时间</span><input v-model="draft.time" aria-label="开始时间" type="time" required :disabled="busy" /></label><label class="field"><span>结束时间（可选）</span><input v-model="draft.endTime" aria-label="结束时间" type="time" :disabled="busy" /></label></template></div>
      <label class="field"><span>备注（可选）</span><textarea v-model="draft.notes" aria-label="日程备注" rows="3" maxlength="2000" placeholder="地点、准备事项或其他补充信息" :disabled="busy" /></label>
      <p v-if="formError" class="inline-message error" role="alert">{{ formError }}</p>
      <div class="agenda-form-actions"><button type="button" class="button secondary" :disabled="busy" @click="finish">取消</button><button type="submit" @click="submitInSandbox" class="button primary" :disabled="busy || !ready">{{ busy ? '保存中…' : '保存日程' }}</button></div>
    </form>
  </section>
</template>

<style scoped>
.agenda-heading, .agenda-form-heading, .agenda-actions, .agenda-time, .agenda-all-day, .agenda-form-actions, .agenda-empty { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
.agenda-heading, .agenda-form-heading { justify-content: space-between; }
.agenda-heading small, .agenda-eyebrow, .agenda-form-heading span, .agenda-empty, .agenda-event-body p { font-size: 12px; color: var(--text-muted); font-weight: 400; }
.agenda-heading small { margin-left: 8px; }
.agenda-empty { justify-content: center; padding: 20px 0 4px; }
.agenda-event, .agenda-form { display: grid; grid-template-columns: minmax(0,1fr); gap: 10px; border-top: 1px solid var(--border-subtle); margin-top: 12px; padding-top: 12px; }
.agenda-time { color: var(--accent); font: 12px var(--font-mono); }
.agenda-event-body { overflow-wrap: anywhere; border-left: 3px solid var(--accent); padding-left: 10px; }
.agenda-event-body p { white-space: pre-wrap; margin-top: 4px; }
.agenda-actions, .agenda-form-actions { justify-content: flex-end; font-size: 12px; }
.agenda-time-fields { display: flex; gap: 10px; flex-wrap: wrap; }
.agenda-time-fields .field { flex: 1 1 102px; }
.agenda-form-heading { font-weight: 600; }
</style>
