<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { ArrowLeft, Blocks, Clipboard, Database, HardDrive, Keyboard, ListTree, Moon, RefreshCw, Scissors, Settings2, Shield, Sun, Trash2, Upload } from '@lucide/vue'
import type { DoubleTapKey, LocalPreferences, QueryEnvironment } from '../../shared/types'
import UiSwitch from '../../../plugins/sdk/components/UiSwitch.vue'
import SearchBox from '../../../plugins/sdk/components/SearchBox.vue'
import PluginIcon from './components/PluginIcon.vue'
import BrandMark from './components/BrandMark.vue'
import { theme, setTheme } from './theme'
import { desktop, initialState, unwrap } from './api'
import { packages, reason, type InputRule, type Listing } from './extensions'
import QuestionEndpointSettings from '../../../plugins/question-lookup/components/QuestionEndpointSettings.vue'
import type { Preferences, Shortcuts } from '../../../plugins/clipboard/api'

const params = new URLSearchParams(location.search)
const page = ref(params.get('page') === 'settings' ? 'settings' : 'catalog')
const settingsTab = ref(params.get('tab') === 'clipboard' ? 'clipboard' : 'general')
const endpointEnvironment = ref<QueryEnvironment>('test')
const endpointSaving = ref(false)
const state = ref(structuredClone(initialState))
const list = ref<Listing[]>([])
const selected = ref(params.get('plugin') ?? '')
const packageFile = ref<{ path: string; listing: Listing; digest: string }>()
const detail = computed(() => packageFile.value?.listing ?? list.value.find(item => item.manifest.id === selected.value))
const installed = computed(() => list.value.filter(item => item.installed))
const search = ref(''), category = ref(''), toast = ref(''), failure = ref(''), busy = ref(false), loading = ref(true)
const downloadProgress = reactive<Record<string, number>>({})
function formatBytes(bytes?: number | null): string {
  if (!bytes || bytes <= 0) return ''
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  return `${Math.max(1, Math.round(bytes / 1024))} KB`
}
function checkRemoteUpdates() {
  void run(async () => {
    const count = await packages.refresh()
    notify(`已同步远程目录，共 ${count} 个可用插件`)
  })
}
const categories = computed(() => [...new Set(list.value.map(item => item.manifest.category))])
function inputRuleLabel(rule: InputRule): string {
  switch (rule.kind) {
    case 'json-container': return 'JSON 对象或数组'
    case 'image-url': return 'HTTP(S) 图片网址（JPG、JPEG、PNG、WebP、GIF、BMP、SVG）'
    case 'text-prefix': return `前缀 ${rule.prefix}`
  }
}
const filtered = computed(() => list.value.filter(({ manifest: item }) => (!category.value || category.value === item.category) && `${item.name} ${item.description} ${item.features.flatMap(feature => [feature.name, ...feature.aliases]).join(' ')}`.toLowerCase().includes(search.value.trim().toLowerCase())))
const localForm = reactive<LocalPreferences>({ ...initialState.preferences, doubleTapKey: null })
const activeShortcut = ref<HTMLInputElement>()
const clipboardShortcuts = ref<Shortcuts>({ history: null, floating: null, doubleTap: {key:null, floating:false} })
const clipboardPreferences = ref<Preferences>()
const clipboardTap = ref<{key: DoubleTapKey | null; floating: boolean}>({key:null, floating:false})
const clipboardShortcutError = ref('')
const keepClipboardFavorites = ref(true)
const clipboardInputs = [{id:'history', label:'打开「剪贴板」'}, {id:'floating', label:'打开「悬浮剪贴板」'}] as const
const clipboardEnabled = computed(() => list.value.some(item => item.manifest.id === 'clipboard' && item.installed && item.enabled))
const screenshotEnabled = computed(() => list.value.some(item => item.manifest.id === 'screenshot' && item.installed && item.enabled))
type ScreenshotShortcut = { value: string | null; error: string }
const screenshotShortcut = ref<ScreenshotShortcut>({ value: null, error: '' })
const shortcutRecording = ref(false)
const stops: (() => void)[] = []
let shortcutRecordingTask: Promise<void> = Promise.resolve()
let loadedPreferences = false, revision = 0
watch([clipboardEnabled, page, settingsTab], ([enabled, currentPage, tab]) => {
  if (enabled && currentPage === 'settings' && tab === 'clipboard') void readClipboardSettings()
}, { immediate: true })
watch([screenshotEnabled, page, settingsTab], async ([enabled, currentPage, tab]) => {
  if (!enabled || currentPage !== 'settings' || tab !== 'screenshot') return
  try { screenshotShortcut.value = await invoke<ScreenshotShortcut>('screenshot_shortcut') }
  catch (error) { failure.value = reason(error) }
}, { immediate: true })
async function readClipboardSettings() {
  try {
    const result = await invoke<{preferences: Preferences; shortcuts: Shortcuts; shortcutError: string}>('clipboard_settings', {operation:'settings'})
    clipboardPreferences.value = result.preferences
    clipboardShortcuts.value = result.shortcuts
    clipboardTap.value = {...result.shortcuts.doubleTap}
    clipboardShortcutError.value = result.shortcutError
  }
  catch (error) { failure.value = reason(error) }
}
function focusShortcut(event: FocusEvent) {
  activeShortcut.value = event.currentTarget as HTMLInputElement
  setShortcutRecording(true)
}
function blurShortcut(event: FocusEvent) {
  if (activeShortcut.value !== event.currentTarget) return
  activeShortcut.value = undefined
  setShortcutRecording(false)
}
function formatShortcut(value: string): string {
  const mac = state.value.platform === 'darwin'
  const labels: Record<string, string> = { CommandOrControl: mac ? 'Cmd' : 'Ctrl', Command: 'Cmd', Meta: 'Cmd', Control: 'Ctrl', Option: mac ? 'Option' : 'Alt', Alt: mac ? 'Option' : 'Alt' }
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
  if (shortcutRecording.value && activeShortcut.value && document.activeElement === activeShortcut.value) {
    setCapturedShortcut(activeShortcut.value, shortcut)
  }
}
function onWindowBlur(): void { if (shortcutRecording.value) setShortcutRecording(false) }
watch([page, settingsTab], () => {
  if (activeShortcut.value) {
    activeShortcut.value = undefined
    setShortcutRecording(false)
  }
})
function onWindowFocus(): void {
  void refresh()
  if (activeShortcut.value && document.activeElement === activeShortcut.value) setShortcutRecording(true)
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
  const combination = [event.metaKey ? 'Command' : '', event.ctrlKey ? 'Control' : '', event.altKey ? 'Alt' : '', event.shiftKey ? 'Shift' : '', key].filter(Boolean).join('+')
  setCapturedShortcut(event.currentTarget as HTMLInputElement, combination)
}
function setCapturedShortcut(input: HTMLInputElement, combination: string) {
  const feature = input.dataset.clipboardShortcut
  if (feature === 'history' || feature === 'floating') saveClipboardShortcut(feature, combination)
  else if (input.dataset.screenshotShortcut !== undefined) saveScreenshotShortcut(combination)
  else localForm.shortcut = combination
}
function saveScreenshotShortcut(value: string | null) {
  void run(async () => {
    screenshotShortcut.value = await invoke<ScreenshotShortcut>('save_screenshot_shortcut', { value })
  }, value ? '截图快捷键已保存' : '截图快捷键已清除')
}
function saveClipboardShortcut(feature: 'history' | 'floating', value: string | null) {
  void run(async () => {
    clipboardShortcuts.value = await invoke<Shortcuts>('save_clipboard_shortcut', {feature, value})
  }, value ? '剪贴板快捷键已保存' : '剪贴板快捷键已清除')
}
function saveClipboardTap() {
  void run(async () => {
    await invoke('clipboard_settings', {operation:'doubleTap', args:{settings:clipboardTap.value}})
    clipboardShortcutError.value = ''
  }, '双击唤起设置已保存')
}
function saveClipboardPreferences() {
  if (!clipboardPreferences.value) return
  void run(() => invoke('clipboard_settings', {operation:'preferences', args:{preferences:clipboardPreferences.value}}), '剪贴板偏好已保存')
}
function askClearClipboard() {
  confirmation.value = {
    title: '清空剪贴板历史？',
    text: keepClipboardFavorites.value ? '已收藏的条目会保留。' : '收藏也会被删除，此操作不可恢复。',
    submit: () => void run(() => invoke('clipboard_settings', {operation:'clear', args:{keepFavorites:keepClipboardFavorites.value}}), '剪贴板历史已清空'),
  }
}

function notify(message: string) { toast.value = message }
async function refresh() {
  const current = ++revision
  try {
    const [next, catalog] = await Promise.all([desktop.state(), packages.list()])
    if (current !== revision) return
    list.value = catalog
    state.value = unwrap(next)
    if (!loadedPreferences) { Object.assign(localForm, state.value.preferences); loadedPreferences = true }
  } catch (error) { if (current === revision) failure.value = reason(error) }
  finally { if (current === revision) loading.value = false }
}
async function run(action: () => Promise<unknown>, message?: string) {
  if (busy.value) return
  busy.value = true; toast.value = ''; failure.value = ''
  try { await action(); if (message) notify(message); await refresh() }
  catch (error) { failure.value = reason(error) }
  finally { busy.value = false }
}
function navigate(next: string) {
  if (next === 'clipboard-settings') {
    navigate('settings')
    settingsTab.value = 'clipboard'
    return
  }
  page.value = next.startsWith('plugin:') ? 'catalog' : ['settings', 'features'].includes(next) ? next : 'catalog'
  selected.value = next.startsWith('plugin:') ? next.slice(7) : ''
  packageFile.value = undefined; search.value = ''; category.value = ''; failure.value = ''; toast.value = ''
}
function select(item: Listing) { packageFile.value = undefined; selected.value = item.manifest.id }
function open(item: Listing, feature = item.manifest.features[0]) {
  void run(() => packages.open({ key: `${item.manifest.id}/${feature.id}`, plugin: item, feature }))
}
function importPackage() {
  void run(async () => {
    const value = await packages.inspect()
    if (value) { navigate('catalog'); packageFile.value = { path: value[0], listing: value[1], digest: value[2] }; selected.value = value[1].manifest.id }
  })
}
const matchedInstalled = computed(() => installed.value.find(item => item.manifest.id === detail.value?.manifest.id))
const permissionNames: Record<string, string> = {
  storage: '插件存储', 'clipboard.read': '读取文本剪贴板', 'clipboard.write': '写入文本剪贴板',
  'native.authenticator': '加密保险库、凭据库和文件选择', 'files.readText': '选择并读取文本文件', worker: '平台工作进程',
  'native.question': '题目接口与分环境地址', 'images.remote': '加载外部图片',
  'native.clipboard': '后台剪贴板历史、原生粘贴和拖拽',
  'native.screenshot': '采集显示器画面，复制、保存和置顶截图',
  'native.vocab': '本地 .apkg 词库解析、离线发音与自定义数据目录',
}
function install(item: Listing) {
  void run(async () => {
    downloadProgress[item.manifest.id] = 0
    try {
      await packages.install(item.manifest.id, packageFile.value?.path, packageFile.value?.digest)
      packageFile.value = undefined
      selected.value = item.manifest.id
    } finally {
      delete downloadProgress[item.manifest.id]
    }
  }, matchedInstalled.value ? '插件已更新' : '插件已安装')
}
const confirmation = ref<{ title: string; text: string; submit: () => void }>()
function manage(item: Listing, action: 'enable' | 'disable' | 'uninstall') {
  const submit = () => void run(() => packages.manage(item.manifest.id, action), { enable: '插件已启用', disable: '插件已停用', uninstall: '插件已卸载' }[action])
  if (action === 'uninstall') confirmation.value = { title: `卸载「${item.manifest.name}」？`, text: '已保存的插件数据会保留。', submit }
  else submit()
}
function clear(item: Listing) {
  confirmation.value = { title: `永久清除「${item.manifest.name}」的数据？`, text: '此操作不可恢复。', submit: () => void run(() => packages.clear(item.manifest.id), '插件存储数据已清除') }
}
function confirmAction() { const submit = confirmation.value?.submit; confirmation.value = undefined; submit?.() }
function saveLocal() { void run(async () => unwrap(await desktop.savePreferences({ ...localForm })), '设置已保存') }
function chooseStorageDirectory() {
  void run(async () => {
    if (unwrap(await desktop.chooseStorageDirectory())) notify('本机存储目录已更新')
  })
}
function key(event: KeyboardEvent) {
  if (event.isComposing || event.defaultPrevented) return
  if (event.key === 'Escape') { if (confirmation.value) confirmation.value = undefined; else if (detail.value) navigate('catalog'); else void desktop.hide() }
}
onMounted(() => {
  stops.push(desktop.onChanged(() => void refresh()), desktop.onNavigate(navigate), desktop.onShortcutCaptured(captureRegisteredShortcut), desktop.onNotice(notify))
  if (isTauri()) {
    void listen<{ id: string; percent: number }>('plugin:download-progress', event => {
      downloadProgress[event.payload.id] = event.payload.percent
    }).then(stop => stops.push(stop)).catch(() => {})
  }
  window.addEventListener('blur', onWindowBlur); window.addEventListener('focus', onWindowFocus)
  void refresh()
})
onUnmounted(() => {
  revision++; stops.forEach(stop => stop()); window.removeEventListener('blur', onWindowBlur); window.removeEventListener('focus', onWindowFocus)
  if (shortcutRecording.value) setShortcutRecording(false)
})
</script>

<template>
  <main class="manager" aria-label="WorkTool 管理中心" @keydown="key">
    <header class="manager-bar">
      <span class="manager-brand"><BrandMark /><strong>WorkTool</strong></span>
      <nav aria-label="管理中心">
        <button :aria-current="page === 'catalog' ? 'page' : undefined" @click="navigate('catalog')"><Blocks :size="16" />插件中心</button>
        <button :aria-current="page === 'features' ? 'page' : undefined" @click="navigate('features')"><ListTree :size="16" />所有功能</button>
        <button :aria-current="page === 'settings' ? 'page' : undefined" @click="navigate('settings')"><Settings2 :size="16" />设置</button>
      </nav>
      <div class="segmented theme-switcher" role="group" aria-label="主题切换">
        <button :class="{ active: theme === 'light' }" aria-label="白色主题" :aria-pressed="theme === 'light'" @click="setTheme('light')"><Sun :size="14" />白色</button>
        <button :class="{ active: theme === 'dark' }" aria-label="黑色主题" :aria-pressed="theme === 'dark'" @click="setTheme('dark')"><Moon :size="14" />黑色</button>
      </div>
    </header>
    <div v-if="confirmation" class="modal-backdrop" @click.self="confirmation = undefined">
      <section class="modal-box wt-dialog" role="alertdialog" aria-modal="true" aria-labelledby="manage-dialog-title"><h2 id="manage-dialog-title">{{ confirmation.title }}</h2><p>{{ confirmation.text }}</p><div class="tag-row"><button class="button secondary" @click="confirmation = undefined">取消</button><button class="button danger-solid" @click="confirmAction">确认</button></div></section>
    </div>
    <div v-if="failure || toast" class="manager-status" :class="{ 'status-error': failure }" :role="failure ? 'alert' : 'status'">{{ failure || toast }}</div>
    <div v-if="page === 'catalog'" class="manager-split">
      <aside class="manager-side">
        <h2>已安装 <span>{{ installed.length }}</span></h2>
        <p v-if="loading" class="quiet">正在读取插件…</p>
        <p v-else-if="!installed.length" class="quiet">暂无已安装插件</p>
        <button v-for="item in installed" :key="item.manifest.id" class="installed-link" :class="{ selected: selected === item.manifest.id }" @click="select(item)">
          <PluginIcon :id="item.manifest.id" :src="item.iconUrl" :size="24" /><span>{{ item.manifest.name }}</span><small :class="{ active: item.running }"><i v-if="item.running" class="status-dot pulse" />{{ item.running ? '运行中' : item.enabled ? '就绪' : '已停用' }}</small>
        </button>
      </aside>
      <section class="manager-content">
        <template v-if="detail">
          <button class="text-button" @click="navigate('catalog')"><ArrowLeft :size="15" />返回插件目录</button>
          <header class="plugin-detail-heading">
            <PluginIcon :id="detail.manifest.id" :src="detail.iconUrl" :size="56" />
            <div><h1>{{ detail.manifest.name }}</h1><div class="tag-row"><span class="badge">{{ detail.manifest.version }}</span><span class="badge badge-accent">{{ detail.source === 'official' ? 'WorkTool 官方' : '本地插件包' }}</span><span class="badge">{{ detail.manifest.category }}</span><span v-if="detail.sizeBytes" class="badge">{{ formatBytes(detail.sizeBytes) }}</span>
                <span v-if="detail.running" class="badge badge-emerald"><i class="status-dot pulse" />运行中 ({{ detail.running }})</span>
              </div>
              <p class="detail-description">{{ detail.manifest.description }}</p>
            </div>
          </header>
          <div class="tag-row detail-actions">
            <button v-if="packageFile || !detail.installed || detail.catalogVersion && detail.catalogVersion !== detail.manifest.version" class="button primary" :disabled="busy || !!matchedInstalled?.running" @click="install(detail)">{{ downloadProgress[detail.manifest.id] !== undefined ? `下载中 ${downloadProgress[detail.manifest.id]}%…` : matchedInstalled ? '更新' : (detail.remoteAvailable && !packageFile ? '下载并安装' : '安装') }}</button>
            <button v-if="detail.installed && detail.enabled && !packageFile" class="button primary" :disabled="busy" @click="open(detail)">打开</button>
            <button v-if="detail.installed && !packageFile" class="button secondary" :disabled="busy || !!detail.running" @click="manage(detail, detail.enabled ? 'disable' : 'enable')">{{ detail.enabled ? '停用' : '启用' }}</button>
            <button v-if="detail.installed && !packageFile" class="button danger" :disabled="busy || !!detail.running" @click="manage(detail, 'uninstall')"><Trash2 :size="14" />卸载</button>
            <button v-if="(detail.manifest.permissions.includes('storage') || detail.manifest.id === 'clipboard') && !packageFile" class="button secondary" :disabled="busy || !!detail.running" @click="clear(detail)">清除存储数据</button>
          </div>
          <section class="detail-section"><h2>功能入口</h2><div class="feature-list-card"><div v-for="entry in detail.manifest.features" :key="entry.id" class="feature-row"><div><strong>{{ entry.name }}</strong><small>{{ entry.aliases.join(' · ') }}</small></div><button v-if="detail.installed && detail.enabled" class="button soft sm" :disabled="busy" @click="open(detail, entry)">打开</button></div></div></section>
          <section class="detail-section"><h2>权限</h2><div class="tag-row"><span v-for="permission in detail.manifest.permissions" :key="permission" class="badge"><Shield :size="12" />{{ permissionNames[permission] || permission }}</span><span v-if="!detail.manifest.permissions.length" class="quiet">无额外权限</span></div></section>
        </template>
        <template v-else>
          <header class="manager-heading"><h1>插件目录</h1><div class="tag-row"><button class="button secondary" :disabled="busy" @click="checkRemoteUpdates"><RefreshCw :size="15" />检查更新</button><button class="button secondary" :disabled="busy" @click="importPackage"><Upload :size="16" />安装本地包</button></div></header>
          <SearchBox class="manager-search"><input v-model="search" placeholder="搜索插件或功能" aria-label="搜索插件或功能" /></SearchBox>
          <div class="chip-bar"><button class="chip" :class="{ selected: category === '' }" @click="category = ''">全部 ({{ list.length }})</button><button v-for="item in categories" :key="item" class="chip" :class="{ selected: category === item }" @click="category = item">{{ item }}</button></div>
          <h2 v-if="search" class="search-heading">搜索结果</h2>
          <div class="plugin-directory">
            <button v-for="item in filtered" :key="item.manifest.id" class="directory-card" @click="select(item)">
              <PluginIcon :id="item.manifest.id" :src="item.iconUrl" />
              <span class="directory-card-info">
                <span class="directory-card-top">
                  <strong>{{ item.manifest.name }}</strong>
                  <span class="badge" :class="!item.installed ? 'badge-accent' : item.enabled ? 'badge-emerald' : ''">{{ item.installed ? (item.enabled ? '已安装' : '已停用') : '可安装' }}</span>
                </span>
                <span class="description">{{ item.manifest.description }}</span>
                <span class="directory-card-meta">v{{ item.manifest.version }} · {{ item.manifest.category }} · {{ item.manifest.features.length }} 个入口<template v-if="item.sizeBytes"> · {{ formatBytes(item.sizeBytes) }}</template></span>
              </span>
            </button>
          </div>
          <p v-if="!loading && !filtered.length" class="quiet">没有符合条件的插件</p>
        </template>
      </section>
    </div>
    <div v-else-if="page === 'features'" class="manager-content feature-list">
      <header class="manager-heading"><h1>所有功能</h1></header>
      <SearchBox class="manager-search"><input v-model="search" placeholder="搜索名称或别名" aria-label="搜索名称或别名" /></SearchBox>
      <section v-for="item in filtered.filter(entry => entry.installed)" :key="item.manifest.id" class="detail-section">
        <h2 class="feature-plugin"><PluginIcon :id="item.manifest.id" :src="item.iconUrl" :size="24" />{{ item.manifest.name }} <span class="badge">{{ item.manifest.features.length }} 项</span></h2>
        <div class="feature-list-card">
        <div v-for="entry in item.manifest.features" :key="entry.id" class="feature-row"><div><strong>{{ entry.name }}</strong><small>{{ entry.aliases.join(' · ') }}</small></div><span v-if="entry.input" class="badge badge-indigo">{{ inputRuleLabel(entry.input) }} · {{ entry.input.maxBytes.toLocaleString() }} B</span><button class="button soft sm" :disabled="busy || !item.enabled" @click="open(item, entry)">打开</button></div>
        </div>
      </section>
      <p v-if="!loading && !filtered.some(item => item.installed)" class="quiet">没有符合条件的已安装功能</p>
    </div>
    <div v-else class="manager-split">
      <aside class="manager-side settings-side"><h2>宿主设置</h2>
        <button :class="{ selected: settingsTab === 'general' }" @click="settingsTab = 'general'"><Keyboard :size="17" />桌面与快捷键</button>
        <button :class="{ selected: settingsTab === 'storage' }" @click="settingsTab = 'storage'"><HardDrive :size="17" />本机存储</button>
        <h2 v-if="clipboardEnabled || screenshotEnabled || installed.some(item => item.manifest.id === 'question-lookup')">插件设置</h2>
        <button v-if="clipboardEnabled" :class="{ selected: settingsTab === 'clipboard' }" @click="settingsTab = 'clipboard'"><Clipboard :size="16" />剪贴板</button>
        <button v-if="screenshotEnabled" :class="{ selected: settingsTab === 'screenshot' }" @click="settingsTab = 'screenshot'"><Scissors :size="16" />截图</button>
        <button v-if="installed.some(item => item.manifest.id === 'question-lookup')" :class="{ selected: settingsTab === 'question-lookup' }" @click="settingsTab = 'question-lookup'"><Database :size="16" />题目数据查询</button>
      </aside>
      <section class="manager-content">
        <template v-if="settingsTab === 'general'">
          <header class="manager-heading"><h1>桌面与快捷键</h1></header>
          <form class="settings-lines" @submit.prevent="saveLocal">
            <h2>启动器唤起</h2>
            <label class="settings-line"><span><strong>全局唤起快捷键</strong><small>点击输入框后录入组合键</small></span><input :value="formatShortcut(localForm.shortcut)" aria-label="全局唤起快捷键" readonly @focus="focusShortcut" @blur="blurShortcut" @keydown="captureShortcut" /></label>
            <label v-if="state.platform === 'darwin' || state.platform === 'win32'" class="settings-line">
              <span><strong>双击按键唤起</strong><small>{{ state.platform === 'darwin' ? '连续轻按并松开同一个修饰键两次。首次使用需开启输入监控。' : '连续轻按并松开同一个修饰键两次。' }}</small></span>
              <select v-model="localForm.doubleTapKey" aria-label="双击按键唤起">
                <option :value="null">关闭</option>
                <option value="control">Ctrl</option><option value="shift">Shift</option>
                <option value="alt">{{ state.platform === 'darwin' ? 'Option' : 'Alt' }}</option>
                <option value="meta">{{ state.platform === 'darwin' ? 'Command' : 'Windows' }}</option>
              </select>
            </label>
            <label class="settings-line"><span><strong>桌面悬浮按钮</strong><small>拖动后自动吸边并记住位置</small></span><UiSwitch v-model="localForm.floating" /></label>
            <div class="form-actions">
              <button class="button secondary" type="button" @click="localForm.shortcut = initialState.preferences.shortcut">恢复默认快捷键</button>
              <button v-if="state.platform === 'darwin'" class="button secondary" type="button" @click="localForm.shortcut = 'Alt+Space'">使用 Option + 空格</button>
              <button class="button primary" :disabled="busy" type="submit">保存设置</button>
            </div>
          </form>
        </template>
        <template v-else-if="settingsTab === 'clipboard'">
          <header class="manager-heading"><h1>剪贴板</h1></header>
          <section v-if="clipboardEnabled" class="settings-lines detail-section" aria-label="剪贴板快捷键">
            <h2>剪贴板快捷键</h2>
            <form v-if="state.platform === 'darwin' || state.platform === 'win32'" @submit.prevent="saveClipboardTap">
              <label class="settings-line">
                <span><strong>双击按键唤起</strong><small>{{ state.platform === 'darwin' ? '连续轻按并松开同一按键两次。需要系统输入监控权限。' : '连续轻按并松开同一按键两次。' }}</small></span>
                <select v-model="clipboardTap.key" aria-label="剪贴板双击按键">
                  <option :value="null">关闭</option><option value="control">Ctrl</option><option value="shift">Shift</option>
                  <option value="alt">{{ state.platform === 'darwin' ? 'Option' : 'Alt' }}</option>
                  <option value="meta">{{ state.platform === 'darwin' ? 'Command' : 'Windows' }}</option>
                </select>
              </label>
              <label class="settings-line"><span>打开方式</span><select v-model="clipboardTap.floating" :disabled="!clipboardTap.key"><option :value="false">剪贴板</option><option :value="true">悬浮剪贴板</option></select></label>
              <div class="form-actions"><button class="button primary" :disabled="busy || !clipboardPreferences" type="submit">保存双击设置</button></div>
            </form>
            <div v-for="shortcut in clipboardInputs" :key="shortcut.id" class="settings-line">
              <label :for="'clipboard-shortcut-' + shortcut.id"><strong>{{ shortcut.label }}</strong><small>点击输入框后按下组合键，立即保存</small></label>
              <input :id="'clipboard-shortcut-' + shortcut.id" :data-clipboard-shortcut="shortcut.id" :value="formatShortcut(clipboardShortcuts[shortcut.id] || '')"
                placeholder="未设置" readonly @focus="focusShortcut" @blur="blurShortcut" @keydown="captureShortcut" />
              <button class="button secondary" :disabled="busy || !clipboardShortcuts[shortcut.id]" @click="saveClipboardShortcut(shortcut.id, null)">清除</button>
            </div>
            <p v-if="clipboardShortcutError" class="quiet status-error" role="alert">{{ clipboardShortcutError }}</p>
          </section>
          <form v-if="clipboardPreferences" class="settings-lines detail-section" aria-label="剪贴板偏好" @submit.prevent="saveClipboardPreferences">
            <h2>操作方式</h2>
            <label class="settings-line">按回车键<select v-model="clipboardPreferences.enter"><option value="paste">执行粘贴</option><option value="copy">复制</option></select></label>
            <label class="settings-line">鼠标双击<select v-model="clipboardPreferences.doubleClick"><option value="paste">执行粘贴</option><option value="copy">复制</option></select></label>
            <div class="settings-line">
              <label for="clip-separator">多选文本分隔符</label>
              <textarea id="clip-separator" v-model="clipboardPreferences.separator" rows="2" maxlength="256" />
              <button class="button secondary sm" type="button" @click="clipboardPreferences.separator = '\n'">使用换行分隔</button>
            </div>
            <h2 class="detail-section">历史记录</h2>
            <label class="settings-line">记录到本机<UiSwitch v-model="clipboardPreferences.recording" /></label>
            <label class="settings-line">普通历史条数<input v-model.number="clipboardPreferences.maxItems" type="number" min="1" max="5000" required /></label>
            <label class="settings-line">普通历史容量（MiB）<input v-model.number="clipboardPreferences.maxMib" type="number" min="1" max="256" required /></label>
            <div class="form-actions"><button class="button primary" type="submit" :disabled="busy">保存偏好设置</button></div>
          </form>
          <div v-if="clipboardPreferences" class="settings-lines detail-section">
            <label class="settings-line">清空时保留收藏<UiSwitch v-model="keepClipboardFavorites" /></label>
            <button class="button danger" :disabled="busy" @click="askClearClipboard">清空历史…</button>
          </div>
        </template>
        <template v-else-if="settingsTab === 'screenshot'">
          <header class="manager-heading"><h1>截图</h1></header>
          <section v-if="screenshotEnabled" class="settings-lines" aria-label="截图快捷键设置">
            <div class="settings-line">
              <label for="screenshot-shortcut"><strong>全局截图快捷键</strong><small>点击输入框后按下组合键，立即保存</small></label>
              <input id="screenshot-shortcut" data-screenshot-shortcut :value="formatShortcut(screenshotShortcut.value || '')"
                placeholder="未设置" readonly @focus="focusShortcut" @blur="blurShortcut" @keydown="captureShortcut" />
              <button class="button secondary" :disabled="busy || !screenshotShortcut.value" @click="saveScreenshotShortcut(null)">清除</button>
            </div>
            <p v-if="screenshotShortcut.error" class="quiet status-error" role="alert">{{ screenshotShortcut.error }}</p>
          </section>
        </template>
        <template v-else-if="settingsTab === 'storage'">
          <header class="manager-heading"><h1>本机存储</h1></header>
          <div class="settings-line card storage-directory">
            <span><strong>当前目录</strong><small>{{ state.storageDirectory }}</small></span>
            <button class="button secondary" :disabled="busy || !state.storageDirectory" @click="chooseStorageDirectory">选择目录…</button>
          </div>
          <p class="callout">收藏、历史、日程和插件设置随目录迁移。验证器使用独立的本机加密保险库。</p>
          <p v-if="state.legacyDatabase" class="quiet">旧版仅存于 MySQL 的数据仍在原库。本机存储使用已有的本机记录。</p>
        </template>
        <template v-else>
          <header class="manager-heading"><h1>题目数据查询</h1></header>
          <div class="settings-line"><label for="endpoint-environment">配置环境</label>
            <select id="endpoint-environment" :class="{ production: endpointEnvironment === 'production' }" v-model="endpointEnvironment" :disabled="endpointSaving">
              <option value="test">测试环境</option><option value="production">正式环境</option>
            </select>
          </div>
          <QuestionEndpointSettings :environment="endpointEnvironment" :api="desktop" @busy="endpointSaving = $event" />
        </template>
      </section>
    </div>
  </main>
</template>
