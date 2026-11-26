<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow'
import { ArrowLeft, ExternalLink, MoreHorizontal, Pin, X } from '@lucide/vue'
import { desktop } from '../api'
import { reason, type Initialization } from '../extensions'

const runtime = ref<Initialization>(), frame = ref<HTMLIFrameElement>(), error = ref('')
const loading = ref(true), dirty = ref(false), menu = ref(false), confirmClose = ref(false)
const changingWindow = ref(false)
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
function connect(event: MessageEvent) {
  if (!runtime.value || !frame.value?.contentWindow || event.source !== frame.value.contentWindow || event.origin !== 'null') return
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
      const value = await invoke('runtime_request', { operation: data.operation, args: data.args ?? {} })
      if (data.operation === 'workspace.dirty') dirty.value = data.args.dirty === true
      port?.postMessage({ id: data.id, result: { ok: true, data: value } })
    } catch (failure) { port?.postMessage({ id: data.id, result: { ok: false, error: reason(failure) } }) }
    finally { pending-- }
  }
  let legacyEnvironment: string | undefined
  if (runtime.value.manifest.id === 'question-lookup') {
    try { legacyEnvironment = localStorage.getItem('worktool.question-lookup.environment') ?? undefined }
    catch { /* WebView storage may be disabled */ }
  }
  frame.value.contentWindow.postMessage({ type: 'worktool:connect', version: 1, activation: { feature: runtime.value.feature, input: runtime.value.input, legacyEnvironment } }, '*', [channel.port2])
  runtime.value.input = null
}
function key(event: KeyboardEvent) {
  if (event.key !== 'Escape') return
  if (confirmClose.value) confirmClose.value = false
  else if (menu.value) menu.value = false
  else if (runtime.value) void action('back')
}
onMounted(async () => {
  window.addEventListener('message', connect)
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
onUnmounted(() => { window.removeEventListener('message', connect); port?.close(); clearTimeout(timeout); stops.forEach(stop => stop()) })
</script>

<template>
  <main class="runtime-shell" @keydown="key">
    <header class="runtime-bar">
      <button class="icon-button" title="返回启动器" aria-label="返回启动器" :disabled="!runtime" @click="action('back')"><ArrowLeft :size="18" /></button>
      <div class="runtime-title" :title="runtime?.detached ? '双击最大化或还原' : '双击分离并最大化'" @dblclick="action('toggle-maximize')">
        <img v-if="runtime" :src="runtime.iconUrl" width="29" height="29" alt="" draggable="false" />
        <strong>{{ runtime?.manifest.name ?? 'WorkTool' }}</strong>
        <span v-if="feature?.name && feature.name !== runtime?.manifest.name" class="wt-label">{{ feature.name }}</span>
      </div>
      <div class="runtime-actions">
        <button v-if="!runtime?.detached" class="button secondary" :disabled="!runtime || changingWindow" @click="action('detach')"><ExternalLink :size="15" />分离窗口</button>
        <button v-else class="icon-button" :class="{ 'is-pinned': runtime.pinned }" :aria-pressed="runtime.pinned" aria-label="窗口置顶" title="窗口置顶" @click="action('pin')"><Pin :size="18" /></button>
        <button class="icon-button" aria-label="运行菜单" :aria-expanded="menu" @click="menu = !menu"><MoreHorizontal :size="20" /></button>
        <button v-if="!runtime?.detached" class="icon-button" aria-label="关闭工作区" title="关闭工作区" @click="close"><X :size="18" /></button>
      </div>
      <div v-if="menu" class="launch-menu runtime-menu">
        <button v-if="runtime?.detached" @click="action('toggle-maximize')">最大化／还原</button>
        <button @click="action('minimize')">最小化</button>
        <button @click="close">停止运行</button>
      </div>
    </header>
    <p v-if="error" class="workspace-status status-error" role="alert">{{ error }}</p>
    <p v-else-if="loading" class="workspace-status" role="status">正在启动插件…</p>
    <div v-if="confirmClose" class="wt-dialog-backdrop" @click.self="confirmClose = false">
      <section class="wt-dialog" role="alertdialog" aria-modal="true" aria-labelledby="close-title">
        <h2 id="close-title">关闭工作区？</h2><p>本次未保存的内容将丢弃。</p>
        <div class="tag-row"><button class="button secondary" @click="confirmClose = false">继续编辑</button><button class="button primary" @click="action('destroy-confirmed')">关闭工作区</button></div>
      </section>
    </div>
    <iframe v-if="runtime" ref="frame" :src="runtime.url" sandbox="allow-scripts" referrerpolicy="no-referrer" allow="clipboard-read 'none'; clipboard-write 'none'; camera 'none'; microphone 'none'; geolocation 'none'" :title="runtime.manifest.name" />
  </main>
</template>
