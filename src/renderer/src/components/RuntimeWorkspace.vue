<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow'
import { ArrowLeft, ExternalLink, Maximize, Minus, MoreHorizontal, Pin, X } from '@lucide/vue'
import PluginIcon from './PluginIcon.vue'
import { theme } from '../theme'
import { desktop } from '../api'
import { reason, type Initialization } from '../extensions'

const runtime = ref<Initialization>(), frame = ref<HTMLIFrameElement>(), error = ref('')
const loading = ref(true), dirty = ref(false), menu = ref(false), confirmClose = ref(false)
const changingWindow = ref(false)
const screenshot = new URLSearchParams(location.search).get('view') === 'screenshot'
const feature = computed(() => runtime.value?.manifest.features.find(item => item.id === runtime.value?.feature))
let port: MessagePort | undefined, initialized = false, pending = 0
let activity = true
let timeout: ReturnType<typeof setTimeout>
const stops: (() => void)[] = []
const action = async (name: string) => {
  const current = runtime.value
  const changesWindow = name === 'detach' || name === 'toggle-maximize'
  if (changesWindow) {
    if (!current || changingWindow.value || (name === 'detach' && current.detached)) return
    changingWindow.value = true
  }
  try {
    await invoke('runtime_window', { action: name })
    if (changesWindow && current) current.detached = true
    if (name === 'pin' && current) current.pinned = !current.pinned
  } catch (failure) { error.value = reason(failure) }
  finally {
    if (changesWindow) changingWindow.value = false
    menu.value = false
  }
}
function close() {
  if (dirty.value) { confirmClose.value = true; menu.value = false; return }
  void action('destroy-clean')
}
function notify(event: string, payload?: unknown) { port?.postMessage({ event, payload }) }
watch(theme, value => notify('app:theme', value))
function connect(event: MessageEvent) {
  if (!runtime.value || !frame.value?.contentWindow || event.source !== frame.value.contentWindow || event.origin !== 'null') return
  if (event.data?.type === 'worktool:escape') {
    if (document.hasFocus()) escapeWorkspace()
    return
  }
  if (event.data?.type === 'worktool:clipboard-paste-result') {
    if (typeof event.data.id === 'string' && typeof event.data.applied === 'boolean') {
      void invoke('runtime_request', { operation: 'workspace.clipboard-paste-result', args: { id: event.data.id, applied: event.data.applied } })
        .catch(failure => { error.value = reason(failure) })
    }
    return
  }
  if (event.data?.type === 'worktool:clipboard-double-tap') {
    if (document.hasFocus() && ['control', 'shift', 'alt', 'meta'].includes(event.data.key)) {
      void invoke('runtime_request', { operation: 'workspace.clipboard-tap', args: { key: event.data.key } })
        .catch(failure => { error.value = reason(failure) })
    }
    return
  }
  if (initialized || event.data?.type !== 'worktool:hello' || event.data?.version !== 1) return
  initialized = true
  const channel = new MessageChannel()
  port = channel.port1
  port.onmessage = async ({ data }) => {
    if (data?.type === 'worktool:ready') { loading.value = false; clearTimeout(timeout); notify('window:activity', activity); return }
    if (!Number.isSafeInteger(data?.id) || typeof data.operation !== 'string' || data.operation.length > 80 || pending >= 12) return
    pending++
    try {
      const value = await dispatch(data)
      if (data.operation === 'workspace.dirty') dirty.value = data.args.dirty === true
      port?.postMessage({ id: data.id, result: { ok: true, data: value } }, value instanceof ArrayBuffer ? [value] : [])
    } catch (failure) { port?.postMessage({ id: data.id, result: { ok: false, error: reason(failure) } }) }
    finally { pending-- }
  }
  let legacyEnvironment: string | undefined
  if (runtime.value.manifest.id === 'question-lookup') {
    try { legacyEnvironment = localStorage.getItem('worktool.question-lookup.environment') ?? undefined }
    catch { /* WebView storage may be disabled */ }
  }
  frame.value.contentWindow.postMessage({ type: 'worktool:connect', version: 1, theme: theme.value, activation: { feature: runtime.value.feature, input: runtime.value.input, legacyEnvironment } }, '*', [channel.port2])
  runtime.value.input = null
}
function dispatch(data: { operation: string; args?: Record<string, unknown>; bytes?: unknown }): Promise<unknown> {
  const { operation, args = {}, bytes } = data
  if (screenshot) {
    const prefix = 'native.screenshot.'
    if (runtime.value?.manifest.id !== 'screenshot' || !operation.startsWith(prefix)) throw new Error('当前窗口无权执行此操作')
    const action = operation.slice(prefix.length)
    if (action === 'frame') return invoke<ArrayBuffer>('screenshot_read', { session: args.session })
    if (action === 'copy' || action === 'save' || action === 'pin') {
      if (!(bytes instanceof ArrayBuffer) || typeof args.session !== 'string' || !args.rect) throw new Error('截图成品参数无效')
      return invoke<boolean>('screenshot_submit', bytes, { headers: {
        'worktool-screenshot-operation': action,
        'worktool-screenshot-session': args.session,
        'worktool-screenshot-rect': JSON.stringify(args.rect),
      } })
    }
  }
  return invoke('runtime_request', { operation, args })
}
function escapeWorkspace() {
  if (screenshot) { notify('screenshot:escape'); return }
  if (confirmClose.value) confirmClose.value = false
  else if (menu.value) menu.value = false
  else if (runtime.value?.detached || runtime.value?.manifest.id === 'clipboard') close()
  else if (runtime.value) void action('back')
}
function escapeKey(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || event.repeat) return
  event.preventDefault()
  escapeWorkspace()
}
function focusScreenshot() {
  if (frame.value && document.activeElement !== frame.value) frame.value.focus()
}
function findInJsonEditor(event: KeyboardEvent) {
  if (runtime.value?.manifest.id !== 'json-tools' || loading.value || !port || confirmClose.value) return
  if (event.defaultPrevented || event.isComposing || !(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== 'f') return
  event.preventDefault()
  frame.value?.focus()
  notify('workspace.find')
}
onMounted(async () => {
  window.addEventListener('message', connect)
  window.addEventListener('keydown', escapeKey)
  if (screenshot) {
    try {
      const initialization = await invoke<Initialization>('runtime_initialize')
      if (initialization.feature === 'capture') {
        const webview = getCurrentWebviewWindow()
        const listeners = await Promise.all([
          webview.listen<[number, number] | null>('screenshot:cursor', ({ payload }) => notify('screenshot:cursor', payload)),
          webview.listen<boolean>('screenshot:selection-lock', ({ payload }) => notify('screenshot:selection-lock', payload)),
          webview.listen('screenshot:focus', () => {
            focusScreenshot()
            notify('screenshot:focus')
          }),
        ])
        stops.push(...listeners)
        window.addEventListener('focus', focusScreenshot)
      }
      runtime.value = initialization
      await nextTick()
      if (initialization.feature === 'capture') focusScreenshot()
    } catch (failure) { error.value = reason(failure) }
    return
  }
  window.addEventListener('keydown', findInJsonEditor)
  try {
    stops.push(desktop.onChanged(() => notify('app:changed')))
    stops.push(desktop.onWindowActivity(active => { activity = active; notify('window:activity', active) }))
    stops.push(desktop.onAuthenticatorChanged(() => notify('authenticator:changed')))
    const [initialization] = await Promise.all([
      invoke<Initialization>('runtime_initialize'),
      getCurrentWindow().onCloseRequested(event => { event.preventDefault(); close() }).then(stop => stops.push(stop)),
      listen('runtime:detached', () => { if (runtime.value) runtime.value.detached = true }).then(stop => stops.push(stop)),
      listen<Pick<Initialization, 'detached' | 'pinned'>>('runtime:clipboard-mode', ({payload}) => {
        if (runtime.value?.manifest.id === 'clipboard') Object.assign(runtime.value, payload)
      }).then(stop => stops.push(stop)),
      getCurrentWebviewWindow().listen('runtime:reopened', () => notify('workspace.reopened')).then(stop => stops.push(stop)),
      getCurrentWebviewWindow().listen<{id: string; text: string}>('workspace:clipboard-paste', ({payload}) => {
        frame.value?.contentWindow?.postMessage({type: 'worktool:clipboard-paste', ...payload}, '*')
      }).then(stop => stops.push(stop)),
    ])
    runtime.value = initialization
    if (initialization.manifest.id === 'clipboard') {
      stops.push(await listen('clipboard:changed', () => notify('clipboard:changed')))
    }
    timeout = setTimeout(() => { if (loading.value) { error.value = '插件启动超时。请关闭此工作区后重试。'; loading.value = false } }, 10_000)
  } catch (failure) { error.value = reason(failure); loading.value = false }
  await nextTick()
  await action('shell-ready')
})
onUnmounted(() => {
  window.removeEventListener('message', connect)
  window.removeEventListener('keydown', escapeKey)
  window.removeEventListener('keydown', findInJsonEditor)
  window.removeEventListener('focus', focusScreenshot)
  port?.close(); clearTimeout(timeout); stops.forEach(stop => stop())
})
</script>

<template>
  <main class="runtime-shell" :class="{ 'runtime-screenshot': screenshot }">
    <header v-if="!screenshot" class="runtime-bar">
      <button class="icon-button" title="返回启动器" aria-label="返回启动器" :disabled="!runtime" @click="action('back')"><ArrowLeft :size="18" /></button>
      <div class="runtime-title" :title="runtime?.detached ? '双击最大化或还原' : '双击分离并最大化'" @dblclick="action('toggle-maximize')">
        <PluginIcon v-if="runtime" :id="runtime.manifest.id" :src="runtime.iconUrl" :size="24" />
        <strong>{{ runtime?.manifest.name ?? 'WorkTool' }}</strong>
        <span v-if="feature?.name && feature.name !== runtime?.manifest.name" class="badge">{{ feature.name }}</span>
      </div>
      <div class="runtime-actions">
        <button v-if="!runtime?.detached" class="button secondary sm" :disabled="!runtime || changingWindow" @click="action('detach')"><ExternalLink :size="15" />分离窗口</button>
        <button v-else class="icon-button" :class="{ active: runtime.pinned }" :aria-pressed="runtime.pinned" aria-label="窗口置顶" title="窗口置顶" @click="action('pin')"><Pin :size="18" /></button>
        <button class="icon-button" aria-label="运行菜单" :aria-expanded="menu" @click="menu = !menu"><MoreHorizontal :size="20" /></button>
        <button v-if="!runtime?.detached" class="icon-button" aria-label="关闭工作区" title="关闭工作区" @click="close"><X :size="18" /></button>
      </div>
      <div v-if="menu" class="context-menu runtime-menu">
        <button v-if="runtime?.detached" @click="action('toggle-maximize')"><Maximize :size="14" />最大化／还原</button>
        <button @click="action('minimize')"><Minus :size="14" />最小化</button>
        <button class="danger" @click="close"><X :size="14" />停止运行</button>
      </div>
    </header>
    <p v-if="error" class="workspace-status status-error" role="alert">{{ error }}</p>
    <p v-else-if="loading && !screenshot" class="workspace-status" role="status">正在启动插件…</p>
    <div v-if="confirmClose" class="modal-backdrop" @click.self="confirmClose = false">
      <section class="modal-box wt-dialog" role="alertdialog" aria-modal="true" aria-labelledby="close-title">
        <h2 id="close-title">关闭工作区？</h2><p>本次未保存的内容将丢弃。</p>
        <div class="tag-row"><button class="button secondary" @click="confirmClose = false">继续编辑</button><button class="button danger-solid" @click="action('destroy-confirmed')">关闭工作区</button></div>
      </section>
    </div>
    <iframe v-if="runtime" ref="frame" :src="runtime.url" sandbox="allow-scripts" referrerpolicy="no-referrer" allow="clipboard-read 'none'; clipboard-write 'none'; camera 'none'; microphone 'none'; geolocation 'none'" :title="runtime.manifest.name" />
  </main>
</template>

<style scoped>
.runtime-screenshot { position: fixed; inset: 0; height: auto; overflow: hidden; background: transparent; }
.runtime-screenshot iframe { display: block; height: 100%; }
</style>
