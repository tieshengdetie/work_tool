<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { Activity, ChevronRight, CircleHelp, Database, ExternalLink, HardDrive, Keyboard, LayoutGrid, Monitor, MoreHorizontal, RefreshCw, Search, Settings2, ShieldCheck, Star, UserRound, X } from '@lucide/vue'
import { plugins } from '../../shared/plugins'
import type { AppState, SharedState } from '../../shared/types'
import { desktop, initialState, unwrap } from './api'
import { pageActive, useActiveInterval } from './page-activity'
const DatabaseForm = defineAsyncComponent(() => import('./components/DatabaseForm.vue'))
const PluginHost = defineAsyncComponent(() => import('./components/PluginHost.vue'))
const PluginSettings = defineAsyncComponent(() => import('./components/PluginSettings.vue'))
import PluginIcon from './components/PluginIcon.vue'

const params = new URLSearchParams(location.search)
const state = ref<AppState>(structuredClone(initialState))
const shared = ref<SharedState>({ favorites: [], history: [] })
const page = ref(params.get('page') === 'settings' ? 'settings' : 'all')
const settingsTab = ref('database')
const selectedPlugin = ref(plugins.some(plugin => plugin.id === params.get('plugin')) ? params.get('plugin')! : '')
const pluginSettingsOpen = ref(false)
const search = ref('')
const toast = ref('')
const busy = ref(false)
const about = ref(false)
const refreshing = ref(false)
const localForm = reactive({ shortcut: initialState.preferences.shortcut, floating: true })
const shortcutInput = ref<HTMLInputElement>()
const shortcutRecording = ref(false)
let shortcutRecordingTask: Promise<void> = Promise.resolve()
watch(shortcutInput, input => { if (!input && shortcutRecording.value) setShortcutRecording(false) })
watch([page, selectedPlugin, settingsTab, pluginSettingsOpen], () => { document.querySelector('.content')?.scrollTo({ top: 0 }) }, { flush: 'post' })
let toastTimer: ReturnType<typeof setTimeout>
let disposers: (() => void)[] = []
let loading = false
let disposed = false
let preferencesLoaded = false
const filtered = computed(() => plugins.filter(plugin => `${plugin.name} ${plugin.description} ${plugin.category}`.toLowerCase().includes(search.value.toLowerCase()) && (page.value !== 'favorites' || shared.value.favorites.includes(plugin.id))))
const usingLocalStorage = computed(() => !state.value.database)
const currentTitle = computed(() => selectedPlugin.value ? `${plugins.find(plugin => plugin.id === selectedPlugin.value)?.name ?? '应用'}${pluginSettingsOpen.value ? ' · 设置' : ''}` : page.value === 'settings' ? '设置' : page.value === 'favorites' ? '我的收藏' : page.value === 'recent' ? '最近使用' : '已安装应用')
function formatShortcut(value: string): string {
  const labels: Record<string, string> = { CommandOrControl: state.value.platform === 'darwin' ? 'Cmd' : 'Ctrl', Command: 'Cmd', Meta: 'Cmd', Control: 'Ctrl', Option: 'Alt' }
  return value.split('+').map(key => labels[key] ?? key).join(' + ')
}
function setShortcutRecording(active: boolean): void {
  shortcutRecording.value = active
  shortcutRecordingTask = shortcutRecordingTask.then(async () => {
    const result = await desktop.setShortcutRecording(active)
    if (!result.ok && active && shortcutRecording.value) {
      shortcutRecording.value = false
      notify(result.error)
    }
  })
}
function captureRegisteredShortcut(shortcut: string): void {
  if (shortcutRecording.value && document.activeElement === shortcutInput.value) localForm.shortcut = shortcut
}
function onWindowBlur(): void { if (shortcutRecording.value) setShortcutRecording(false) }
function onWindowFocus(): void {
  void refresh()
  if (shortcutInput.value && document.activeElement === shortcutInput.value) setShortcutRecording(true)
}
function captureShortcut(event: KeyboardEvent): void {
  if (event.key === 'Tab' && !event.ctrlKey && !event.metaKey && !event.altKey) return
  event.preventDefault()
  event.stopPropagation()
  if (event.key === 'Escape') { (event.currentTarget as HTMLInputElement).blur(); return }
  if (['Control', 'Meta', 'Shift', 'Alt'].includes(event.key)) return
  if (!event.ctrlKey && !event.metaKey && !event.altKey) { notify('请同时按住控制键、命令键或选项键，再按其他按键'); return }
  const key = event.code === 'Space' ? 'Space' : event.code.startsWith('Key') ? event.code.slice(3) : event.code.startsWith('Digit') ? event.code.slice(5) : event.key.startsWith('Arrow') ? event.key.slice(5) : event.key
  if (!/^(?:[A-Z0-9]|F\d{1,2}|Space|Enter|Tab|Backspace|Delete|Up|Down|Left|Right|Home|End|PageUp|PageDown)$/.test(key)) { notify('暂不支持这个按键，请换一组组合键'); return }
  localForm.shortcut = [event.metaKey ? 'Command' : '', event.ctrlKey ? 'Control' : '', event.altKey ? 'Alt' : '', event.shiftKey ? 'Shift' : '', key].filter(Boolean).join('+')
}
function searchTools(): void { selectedPlugin.value = ''; pluginSettingsOpen.value = false; page.value = 'all' }
function formatHistoryTime(value: string): string {
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? '时间未知' : new Intl.DateTimeFormat('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hour12: false }).format(date)
}
function notify(message: string): void { toast.value = message; clearTimeout(toastTimer); toastTimer = setTimeout(() => { toast.value = '' }, 5000) }
async function refresh(): Promise<void> {
  if (!pageActive.value || disposed || loading) return
  loading = true
  try {
    const next = unwrap(await desktop.state())
    if (disposed || !pageActive.value) return
    state.value = next
    if (!preferencesLoaded) { Object.assign(localForm, next.preferences); preferencesLoaded = true }
    const value = await desktop.shared()
    if (disposed || !pageActive.value) return
    if (value.ok) shared.value = value.data
    else {
      if (state.value.database) shared.value = { favorites: [], history: [] }
      throw new Error(value.error)
    }
  } catch (error) { notify((error as Error).message) } finally { loading = false }
}
async function run(fn: () => Promise<unknown>, message?: string): Promise<void> {
  busy.value = true
  try { await fn(); if (message) notify(message); await refresh() } catch (error) { notify((error as Error).message) } finally { busy.value = false }
}
function navigate(next: string): void { selectedPlugin.value = ''; pluginSettingsOpen.value = false; page.value = next; search.value = ''; about.value = false }
function handleNavigate(next: string): void {
  if (next.startsWith('plugin:') && plugins.some(plugin => plugin.id === next.slice(7))) { navigate('all'); open(next.slice(7)) }
  else { navigate(next); if (next === 'settings') settingsTab.value = 'database' }
}
function open(id: string): void {
  selectedPlugin.value = id; pluginSettingsOpen.value = false; void run(async () => { unwrap(await desktop.record(id)) })
}
function toggleFavorite(id: string): void { void run(async () => { unwrap(await desktop.favorite(id, !shared.value.favorites.includes(id))) }) }
function detachPlugin(id: string): void { void run(async () => { unwrap(await desktop.openPlugin(id)) }) }
function pluginSettings(id: string): void { selectedPlugin.value = id; pluginSettingsOpen.value = true; page.value = 'all'; search.value = ''; about.value = false }
async function reconnect(): Promise<void> { refreshing.value = true; try { notify(unwrap(await desktop.reconnect())); } catch (error) { notify((error as Error).message) } finally { await refresh(); refreshing.value = false } }
async function saveLocal(): Promise<void> { await run(async () => { unwrap(await desktop.savePreferences({ ...localForm })) }, '本机偏好已保存') }
function preferencesTab(): void { settingsTab.value = 'general'; Object.assign(localForm, state.value.preferences) }
function onKey(event: KeyboardEvent): void {
  if (event.key === 'Escape') { if (about.value) about.value = false; else if (pluginSettingsOpen.value) pluginSettingsOpen.value = false; else if (selectedPlugin.value) selectedPlugin.value = ''; else void desktop.hide() }
  if ((event.ctrlKey || event.metaKey) && event.key === 'k') { event.preventDefault(); navigate('all'); setTimeout(() => document.querySelector<HTMLInputElement>('.search-input')?.focus(), 0) }
}
useActiveInterval(() => { void refresh() }, 30000)
onMounted(async () => {
  disposers = [desktop.onChanged(() => { void refresh() }), desktop.onNavigate(handleNavigate), desktop.onNotice(notify), desktop.onShortcutCaptured(captureRegisteredShortcut)]
  window.addEventListener('keydown', onKey)
  window.addEventListener('focus', onWindowFocus)
  window.addEventListener('blur', onWindowBlur)
  if (selectedPlugin.value) open(selectedPlugin.value)
  await refresh()
})
onUnmounted(() => { disposed = true; if (shortcutRecording.value) setShortcutRecording(false); for (const dispose of disposers) dispose(); window.removeEventListener('keydown', onKey); window.removeEventListener('focus', onWindowFocus); window.removeEventListener('blur', onWindowBlur); clearTimeout(toastTimer) })
</script>

<template>
  <div class="app-shell">
    <header class="app-header">
      <div class="header-tabs">
        <button class="management-tab" aria-label="管理中心" @click="navigate('settings')"><span class="mini-brand"><span class="brand-mark"><i></i><i></i><i></i></span></span>管理中心</button>
        <span class="current-tab">{{ currentTitle }}</span>
      </div>
      <div class="header-search">
        <Search :size="18" />
        <input v-model="search" class="search-input" placeholder="搜索已安装的应用…" aria-label="搜索应用" @input="searchTools" />
        <button v-if="search" class="icon-button" aria-label="清空搜索" @click="search = ''"><X :size="16" /></button>
      </div>
      <button class="icon-button header-more" title="关于桌面工具" aria-label="关于桌面工具" @click="about = true"><MoreHorizontal :size="21" /></button>
      <button class="header-brand" aria-label="返回全部应用" @click="navigate('all')"><span class="brand-mark"><i></i><i></i><i></i></span></button>
    </header>

    <aside class="sidebar">
      <div class="sidebar-heading"><span>已安装应用 ({{ plugins.length }})</span><button class="icon-button" aria-label="应用说明" @click="about = true"><MoreHorizontal :size="18" /></button></div>
      <div class="installed-list">
        <div v-for="plugin in plugins" :key="plugin.id" class="installed-item" :class="{ active: selectedPlugin === plugin.id }">
          <button class="installed-open" @click="open(plugin.id)"><span class="app-icon small"><PluginIcon :id="plugin.id" :size="20" /></span><span>{{ plugin.name }}</span></button>
          <button v-if="plugin.externalDatabase" class="icon-button installed-settings" :aria-label="`${plugin.name}的数据源设置`" @click="pluginSettings(plugin.id)"><Settings2 :size="14" /></button>
        </div>
      </div>
      <nav class="main-nav" aria-label="主导航">
        <button :class="{ active: page === 'all' && !selectedPlugin }" @click="navigate('all')"><LayoutGrid :size="17" />全部应用</button>
        <button :class="{ active: page === 'favorites' && !selectedPlugin }" @click="navigate('favorites')"><Star :size="17" />我的收藏</button>
        <button :class="{ active: page === 'recent' && !selectedPlugin }" @click="navigate('recent')"><Activity :size="17" />最近使用</button>
      </nav>
      <div class="sidebar-bottom">
        <span class="user-avatar"><UserRound :size="21" /></span>
        <div class="local-account"><strong>本机工作区</strong><span>{{ state.status.connected ? '数据库已连接' : usingLocalStorage ? '本机存储' : '数据库未连接' }}</span></div>
        <button :class="['icon-button', { active: page === 'settings' }]" aria-label="设置" title="设置" @click="navigate('settings')"><Settings2 :size="19" /></button>
      </div>
    </aside>

    <div class="main-shell">
      <main class="content" :class="{ 'settings-content': page === 'settings' && !selectedPlugin }">
        <KeepAlive>
          <PluginHost v-if="selectedPlugin === 'question-lookup' && !pluginSettingsOpen" key="question-lookup" id="question-lookup" @back="navigate('all')" @settings="pluginSettings('question-lookup')" />
        </KeepAlive>
        <PluginSettings v-if="selectedPlugin && pluginSettingsOpen" :key="`settings:${selectedPlugin}`" :id="selectedPlugin" :profile="state.pluginDatabases[selectedPlugin] ?? null" :configured="state.storedConnections.includes(`plugin:${selectedPlugin}`)" @back="pluginSettingsOpen = false" @saved="refresh" />
        <PluginHost v-else-if="selectedPlugin && selectedPlugin !== 'question-lookup'" :key="selectedPlugin" :id="selectedPlugin" @back="navigate('all')" @settings="pluginSettings(selectedPlugin)" />
        <template v-else-if="!selectedPlugin && page === 'settings'">
          <header class="page-heading"><h1>设置</h1></header>
          <nav class="settings-nav" aria-label="设置分类">
            <button :class="{ active: settingsTab === 'database' }" @click="settingsTab = 'database'"><Database :size="16" />默认数据库</button>
            <button :class="{ active: settingsTab === 'general' }" @click="preferencesTab"><Keyboard :size="16" />桌面与快捷键</button>
          </nav>
          <div class="settings-main">
            <template v-if="settingsTab === 'general'">
              <section class="settings-card">
                <div class="section-title"><div><h2>桌面与快捷键</h2><p>仅保存在当前电脑。</p></div><span class="pill"><HardDrive :size="13" />本机设置</span></div>
                <form @submit.prevent="saveLocal">
                  <label class="field shortcut-field"><span>唤起应用列表快捷键</span><input ref="shortcutInput" :value="formatShortcut(localForm.shortcut)" readonly aria-label="唤起应用列表快捷键" placeholder="点击这里，然后按下组合键" @focus="setShortcutRecording(true)" @blur="setShortcutRecording(false)" @keydown="captureShortcut" /><small>{{ shortcutRecording ? '正在录制快捷键，按下组合键后点击「保存设置」。' : '点击输入框，直接按下组合键，保存后立即生效。' }}</small></label>
                  <button class="text-button reset-shortcut" type="button" @click="localForm.shortcut = initialState.preferences.shortcut">恢复默认快捷键</button>
                  <label class="tls-option"><input v-model="localForm.floating" type="checkbox" /><span><strong>显示桌面悬浮按钮</strong><small>拖动后自动吸附屏幕边缘，并记住位置。</small></span><Monitor :size="20" /></label>
                  <div class="form-actions"><button class="button primary" type="submit" :disabled="busy">保存设置</button></div>
                </form>
              </section>
              <div class="info-note"><CircleHelp :size="16" /><p>如果快捷键被其他应用占用，保存时会提示，并保留原来的快捷键。</p></div>
            </template>
            <template v-else>
              <section class="settings-card">
                <DatabaseForm scope="app" :configured="state.storedConnections.includes('app')" :profile="state.database" @saved="refresh" />
              </section>
              <div v-if="settingsTab === 'database'" class="settings-footnote"><ShieldCheck :size="16" /><p>连接信息在本机加密保存。切换数据库不会自动迁移已有数据。</p></div>
            </template>
          </div>
        </template>

        <template v-else-if="!selectedPlugin && page === 'recent'">
          <header class="page-heading"><h1>最近使用</h1><span class="section-meta">最多显示 30 条记录</span></header>
          <div v-if="!shared.history.length" class="empty-state"><Activity :size="31" /><h2>暂无使用记录</h2><p>{{ state.status.connected || usingLocalStorage ? '打开应用后，记录会显示在这里。' : '数据库连接中断，暂时无法保存使用记录。' }}</p><button class="button secondary" @click="navigate(state.status.connected || usingLocalStorage ? 'all' : 'settings')">{{ state.status.connected || usingLocalStorage ? '查看应用' : '配置数据库' }}</button></div>
          <div v-else class="history-list"><button v-for="item in shared.history" :key="item.id" class="history-row" @click="open(item.pluginId)"><span class="app-icon"><PluginIcon :id="item.pluginId" :size="22" /></span><span><strong>{{ plugins.find(plugin => plugin.id === item.pluginId)?.name ?? '内置应用' }}</strong><small>{{ item.action }}</small></span><time :datetime="item.createdAt">{{ formatHistoryTime(item.createdAt) }}</time><ChevronRight :size="16" /></button></div>
        </template>

        <template v-else-if="!selectedPlugin">
          <div v-if="page === 'all' && !search" class="overview-banners">
            <button class="overview-banner workspace-banner" aria-label="查看应用说明" @click="about = true"><div><h1>桌面工具</h1><p>{{ plugins.length }} 个已安装应用</p><span>查看应用说明<ChevronRight :size="13" /></span></div><span class="banner-window" aria-hidden="true"><LayoutGrid :size="38" /></span></button>
            <button class="overview-banner database-banner" aria-label="管理默认数据库连接" @click="navigate('settings'); settingsTab = 'database'"><div><h2>{{ state.status.connected ? '数据库已连接' : usingLocalStorage ? '使用本机存储' : '数据库连接中断' }}</h2><p>{{ state.status.connected ? '收藏、设置和使用记录已共享' : usingLocalStorage ? '收藏、设置和使用记录保存在本机' : '恢复连接后继续保存应用数据' }}</p><span>{{ state.status.connected ? '管理连接' : usingLocalStorage ? '配置数据库（可选）' : '重新连接' }}<ChevronRight :size="13" /></span></div><Database class="banner-database" :size="66" aria-hidden="true" /></button>
          </div>
          <header class="tools-heading"><h2>{{ search ? '搜索结果' : page === 'favorites' ? '我的收藏' : '已安装应用' }}<span>{{ filtered.length }}</span></h2><button v-if="state.database && !state.status.connected" class="text-button" :disabled="refreshing" @click="reconnect"><RefreshCw :size="14" :class="{ spin: refreshing }" />重新连接数据库</button><span v-else class="section-meta">本机内置</span></header>
          <div v-if="filtered.length" class="app-list">
            <article v-for="plugin in filtered" :key="plugin.id" class="application-row">
              <button class="application-open" @click="open(plugin.id)"><span class="app-icon"><PluginIcon :id="plugin.id" :size="26" /></span><span class="application-copy"><strong>{{ plugin.name }}</strong><small>{{ plugin.description }}</small></span></button>
            <div class="application-actions"><button class="icon-button favorite-button" :class="{ starred: shared.favorites.includes(plugin.id) }" :disabled="busy" :aria-label="shared.favorites.includes(plugin.id) ? '取消收藏' : '收藏应用'" title="收藏应用" @click="toggleFavorite(plugin.id)"><Star :size="17" /></button><button class="icon-button" aria-label="在独立窗口打开" title="在独立窗口打开" @click="detachPlugin(plugin.id)"><ExternalLink :size="17" /></button><button v-if="plugin.externalDatabase" class="icon-button" aria-label="应用数据源设置" title="应用数据源设置" @click="pluginSettings(plugin.id)"><Settings2 :size="17" /></button></div>
            </article>
          </div>
          <div v-else class="empty-state"><Search v-if="search" :size="31" /><Star v-else :size="31" /><h2>{{ search ? '没有找到相关应用' : '暂无收藏' }}</h2><p>{{ search ? '请试试其他名称或关键词。' : usingLocalStorage ? '点击应用右侧的星标即可收藏，数据会保存在本机。' : '数据库连接中断，暂时无法保存收藏。' }}</p><button class="button secondary" @click="navigate('all')">查看全部应用</button></div>
          <template v-if="page === 'all' && !search">
            <header class="tools-heading quick-heading"><h2>常用设置</h2></header>
            <div class="quick-links"><button @click="navigate('settings'); settingsTab = 'database'"><span class="quick-icon"><Database :size="22" /></span><span><strong>默认数据库</strong><small>应用数据、收藏与使用记录</small></span><ChevronRight :size="16" /></button><button @click="navigate('settings'); preferencesTab()"><span class="quick-icon"><Keyboard :size="22" /></span><span><strong>桌面与快捷键</strong><small>悬浮按钮、全局唤起快捷键</small></span><ChevronRight :size="16" /></button></div>
          </template>
        </template>
      </main>
    </div>
  </div>
  <div v-if="about" class="modal-backdrop" @click.self="about = false">
    <section class="about-modal" role="dialog" aria-modal="true" aria-labelledby="about-title"><button class="icon-button modal-close" aria-label="关闭说明" @click="about = false"><X :size="18" /></button><span class="header-brand"><span class="brand-mark"><i></i><i></i><i></i></span></span><h2 id="about-title">桌面工具<span>版本 {{ state.version }}</span></h2><div class="about-details"><h3>内置应用</h3><p>当前提供工作区连通检查示例，可检查数据保存、外部查询和独立窗口。后续应用随版本更新。</p><h3>数据存储</h3><p>连接信息在本机加密保存。配置默认数据库后应用数据写入 MySQL，未配置时写入本机；外部数据源仅用于查询。</p></div><button class="button primary" @click="about = false">知道了</button></section>
  </div>
  <Transition name="toast"><div v-if="toast" class="toast-message" role="status"><CircleHelp :size="17" />{{ toast }}<button class="icon-button" aria-label="关闭提示" @click="toast = ''"><X :size="15" /></button></div></Transition>
</template>
