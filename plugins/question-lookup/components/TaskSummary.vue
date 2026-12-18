<script setup lang="ts">
import { ref } from 'vue'
import { Braces, CalendarClock } from '@lucide/vue'
import type { TaskInfo } from '../task-data'
import TaskJsonPreview from './TaskJsonPreview.vue'

defineProps<{ info: TaskInfo; active?: boolean }>()
const rawOpen = ref(false)
</script>

<template>
  <section class="settings-card task-summary" aria-label="任务基础信息">
    <div class="section-title"><div><h2><CalendarClock class="summary-icon" :size="17" />任务基础信息</h2><p>{{ info.name || '未命名任务' }} · {{ info.id }}</p></div><button class="text-button" :aria-expanded="rawOpen" @click="rawOpen = !rawOpen"><Braces :size="14" />{{ rawOpen ? '收起原始数据' : '基础信息 JSON' }}</button></div>
    <dl class="task-metadata"><div v-for="field in info.details" :key="field.label"><dt>{{ field.label }}</dt><dd :class="{ enabled: field.label === '错题重练' && info.retrainEnabled }">{{ field.value }}</dd></div></dl>
    <p v-if="info.raw.task_description" class="task-description">{{ info.raw.task_description }}</p>
    <TaskJsonPreview v-if="rawOpen" :key="info.id" :value="info.raw" title="任务基础信息 JSON" :active="active" />
  </section>
</template>

<style scoped>
.task-summary h2 { display: flex; align-items: center; gap: 8px; }
.summary-icon, .task-metadata dd.enabled { color: var(--accent-hover); }
.task-summary .section-title p { overflow-wrap: anywhere; }
.task-metadata { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 14px; }
.task-metadata dt { font-size: 12px; color: var(--text-muted); margin-bottom: 5px; }
.task-metadata dd { font-size: 13px; font-weight: 550; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; }
.task-description { margin-top: 16px; padding-top: 14px; border-top: 1px solid var(--border); font-size: 13px; color: var(--text-secondary); white-space: pre-wrap; overflow-wrap: anywhere; }
.task-summary .task-json { margin-top: 16px; }
@media (max-width: 1000px) { .task-metadata { grid-template-columns: repeat(3, minmax(0, 1fr)); } }
@media (max-width: 760px) { .task-metadata { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
</style>
