<script setup lang="ts">
import { defineAsyncComponent, onMounted, ref } from 'vue'
import { ArrowLeft, CircleHelp, ExternalLink, LoaderCircle, Play, Save, Settings2 } from '@lucide/vue'
import { desktop, unwrap } from '../api'
const QuestionLookup = defineAsyncComponent(() => import('./QuestionLookup.vue'))
const CalendarPlugin = defineAsyncComponent(() => import('./CalendarPlugin.vue'))
const JsonPlugin = defineAsyncComponent(() => import('./JsonPlugin.vue'))
const AuthenticatorPlugin = defineAsyncComponent(() => import('./AuthenticatorPlugin.vue'))

const props = defineProps<{ id: string; detached?: boolean }>()
const emit = defineEmits<{ back: []; settings: [] }>()
const note = ref('')
const sql = ref('')
const result = ref<Record<string, unknown>[] | null>(null)
const message = ref('')
const error = ref(false)
const busy = ref('')
async function action(name: string, fn: () => Promise<string>): Promise<void> {
  busy.value = name; message.value = ''; error.value = false
  try { message.value = await fn() } catch (err) { error.value = true; message.value = (err as Error).message } finally { busy.value = '' }
}
function save(): void { void action('save', async () => { unwrap(await desktop.pluginSet(props.id, 'settings', { note: note.value })); return '示例设置已保存到应用数据存储' }) }
function query(): void { void action('query', async () => { result.value = unwrap(await desktop.pluginQuery(props.id, sql.value)); return `查询完成，返回 ${result.value.length} 行；结果尚未保存` }) }
function saveResult(): void { void action('result', async () => { unwrap(await desktop.pluginSet(props.id, 'last-result', { rows: result.value, savedAt: new Date().toISOString() })); return '查询结果已保存到应用数据存储' }) }
function reloadSettings(): void { void action('load', async () => { const value = unwrap(await desktop.pluginGet(props.id, 'settings')) as { note?: string } | null; note.value = value?.note ?? ''; return '已从应用数据存储重新读取' }) }
function detach(): void { void action('detach', async () => { unwrap(await desktop.openPlugin(props.id)); return '已在独立窗口打开' }) }
onMounted(async () => {
  if (props.id !== 'workspace-check') return
  const stored = await desktop.pluginGet(props.id, 'settings')
  if (stored.ok && stored.data && typeof stored.data === 'object') note.value = String((stored.data as { note?: string }).note ?? '')
  const previous = await desktop.pluginGet(props.id, 'last-result')
  if (previous.ok && previous.data && typeof previous.data === 'object') result.value = (previous.data as { rows: Record<string, unknown>[] }).rows
})
</script>

<template>
  <QuestionLookup v-if="props.id === 'question-lookup'" :detached="props.detached" @back="emit('back')" @settings="emit('settings')" />
  <CalendarPlugin v-else-if="props.id === 'calendar'" :detached="props.detached" @back="emit('back')" />
  <JsonPlugin v-else-if="props.id === 'json-tools'" :detached="props.detached" @back="emit('back')" />
  <AuthenticatorPlugin v-else-if="props.id === 'authenticator'" :detached="props.detached" @back="emit('back')" />
  <section v-else class="plugin-page">
    <div class="plugin-toolbar"><button v-if="!detached" class="text-button" @click="emit('back')"><ArrowLeft :size="15" />返回应用列表</button><span v-else>独立应用窗口</span><button v-if="!detached" class="text-button" @click="detach"><ExternalLink :size="14" />独立窗口</button></div>
    <header class="page-heading"><div><h1>工作区连通检查</h1><p>检查应用数据存储与外部数据源查询。</p></div></header>
    <div class="plugin-notice"><CircleHelp :size="16" /><p>这是内置应用示例，可用于验证数据库连接和数据保存。</p></div>
    <section class="settings-card"><div class="section-title"><div><h2>设置与数据存储</h2><p>配置默认数据库后可在不同设备间共享，未配置时保存在本机。</p></div><span class="pill">应用数据存储</span></div><label class="field"><span>工作区备注</span><textarea v-model="note" rows="3" placeholder="填写备注，验证数据存储" maxlength="4000" /></label><div class="form-actions"><button class="button primary" :disabled="!!busy" @click="save"><Save :size="15" />保存备注</button><button class="button secondary" :disabled="!!busy" @click="reloadSettings">重新读取</button></div></section>
    <section class="settings-card"><div class="section-title"><div><h2>第三方数据源</h2><p>仅支持只读查询，最多返回 200 行。</p></div><button v-if="!detached" class="text-button" @click="emit('settings')"><Settings2 :size="14" />连接设置</button></div><label class="field"><span>数据库查询</span><textarea v-model="sql" class="code-input" rows="3" spellcheck="false" maxlength="20000" placeholder="输入一条只读查询语句" /></label><div class="form-actions"><button class="button primary" :disabled="!!busy || !sql.trim()" @click="query"><LoaderCircle v-if="busy === 'query'" :size="15" class="spin" /><Play v-else :size="15" />执行查询</button><button class="button secondary" :disabled="!!busy || !result" @click="saveResult"><Save :size="15" />保存结果到默认库</button></div><div v-if="result" class="query-result"><pre>{{ JSON.stringify(result, null, 2) }}</pre></div></section>
    <div v-if="message" class="inline-message" :class="{ error }" role="status">{{ message }}</div>
  </section>
</template>
