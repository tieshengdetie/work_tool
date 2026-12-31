<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { AppWindow, Blocks, Clipboard, ExternalLink, Pin, Search, Settings2, X } from '@lucide/vue'
import BrandMark from './BrandMark.vue'
import PluginIcon from './PluginIcon.vue'
import type { LauncherState } from '../../../shared/types'
import { desktop, unwrap } from '../api'
import { entries, inputMatches, keywordMatch, packages, reason, type Entry, type Listing } from '../extensions'
import { APP_ICON_BATCH_SIZE, installedApps, searchInstalledApps, type InstalledApp } from '../installed-apps'

type PluginTile = { key: string; label: string; plugin: Listing; entry?: Entry; input?: string }
type AppTile = { key: string; label: string; app: InstalledApp }
type Tile = PluginTile | AppTile
const plugins = ref<Listing[]>([])
const localApps = ref<InstalledApp[]>([])
const appIcons = ref<Record<string, string | null>>({})
const appsLoading = ref(false), appsError = ref('')
const state = ref<LauncherState>({ connected: false, favorites: [], recent: [] })
const query = ref(''), suggested = ref(''), error = ref('')
const search = ref<HTMLInputElement>()
const shell = ref<HTMLElement>(), body = ref<HTMLElement>(), menuElement = ref<HTMLElement>()
const loaded = ref(false), busy = ref(false), selected = ref('')
const menu = shallowRef<{ tile: PluginTile; x: number; y: number }>()
const index = computed(() => entries(plugins.value))
const input = computed(() => query.value || suggested.value)
const contentMatches = computed(() => input.value ? inputMatches(index.value, input.value) : [])
const imageMatch = computed(() => contentMatches.value.find(entry => entry.key === 'image-preview/preview'))
const clipboardMatch = computed(() => {
  if (!suggested.value || query.value) return
  return imageMatch.value ?? contentMatches.value.find(entry => entry.key === 'json-tools/match') ?? contentMatches.value[0]
})
const clipboardPreview = computed(() => {
  if (!clipboardMatch.value) return ''
  const text = suggested.value.trim()
  const preview = text.slice(0, 160).replace(/[\uD800-\uDBFF]$/, '').replace(/\s+/g, ' ')
  return text.length > 160 ? `${preview}…` : preview
})
const keywords = computed(() => query.value.trim() ? index.value.filter(entry => keywordMatch(entry, query.value)) : [])
const toTile = (entry: Entry, prefix: string, text?: string): PluginTile => ({ key: `${prefix}:${entry.key}`, label: entry.feature.name, plugin: entry.plugin, entry, input: text })
const appTiles = computed(() => searchInstalledApps(localApps.value, query.value).map(app => ({ key: `app:${app.id}`, label: app.name, app })))

watch(appTiles, (tiles, _, onCleanup) => {
  const ids = tiles.map(({ app }) => app.id).filter(id => appIcons.value[id] === undefined)
  if (!ids.length) return
  let cancelled = false
  const snapshot = localApps.value
  const loadIcons = async () => {
    for (let start = 0; start < ids.length && !cancelled; start += APP_ICON_BATCH_SIZE) {
      const batch = ids.slice(start, start + APP_ICON_BATCH_SIZE).filter(id => appIcons.value[id] === undefined)
      if (!batch.length) continue
      const icons = await installedApps.icons(batch).catch(() => undefined)
      if (!icons || snapshot !== localApps.value) return
      for (const id of batch) appIcons.value[id] = icons[id] ?? null
    }
  }
  const timer = window.setTimeout(() => void loadIcons(), 90)
  onCleanup(() => {
    cancelled = true
    window.clearTimeout(timer)
  })
})

const legacyEntry = (id: string) => index.value.find(entry => id === entry.key || id === entry.plugin.manifest.id)
const saved = (entry: Entry) => state.value.favorites.includes(entry.key) || (legacyEntry(entry.plugin.manifest.id)?.key === entry.key && state.value.favorites.includes(entry.plugin.manifest.id))
const recent = computed(() => state.value.recent.flatMap(id => legacyEntry(id) ?? []).filter((entry, i, all) => all.indexOf(entry) === i).slice(0, 7))
const groups = computed<{ title: string; tiles: Tile[] }[]>(() => {
  const matching = { title: suggested.value && !query.value ? '剪贴板匹配' : '输入内容匹配', tiles: contentMatches.value.map(entry => toTile(entry, 'input', input.value)) }
  if (query.value.trim()) return [
    { title: '名称与别名', tiles: keywords.value.map(entry => toTile(entry, 'keyword')) },
    matching,
    { title: '本机应用', tiles: appTiles.value },
  ].filter(group => group.tiles.length)
  return [
    matching,
    { title: '最近使用', tiles: recent.value.map(entry => toTile(entry, 'recent')) },
    { title: '已固定', tiles: index.value.filter(saved).map(entry => toTile(entry, 'pin')) },
    { title: '已安装', tiles: plugins.value.filter(item => item.installed && item.enabled).flatMap(item => {
      const entry = legacyEntry(item.manifest.id); return entry ? [toTile(entry, 'installed')] : []
    }) },
    { title: '可安装', tiles: plugins.value.filter(item => !item.installed).map(plugin => ({ key: `catalog:${plugin.manifest.id}`, label: plugin.manifest.name, plugin })) },
  ].filter(group => group.tiles.length)
})
const tiles = computed(() => groups.value.flatMap(group => group.tiles))
const selection = computed(() => selected.value || (clipboardMatch.value ? `input:${clipboardMatch.value.key}` : ''))
const stops: (() => void)[] = []
let generation = 0
let listRevision = 0
let appsRevision = 0
let appsFresh = false
let catalogReady = Promise.resolve()
let clipboardPending = false
let allowAutoOpen = false
let queuedEnter = false
let lastAutoOpened: string | undefined
async function refreshApps() {
  const revision = ++appsRevision
  appsLoading.value = true
  appsError.value = ''
  try {
    const next = await installedApps.list()
    if (revision === appsRevision) {
      appsFresh = true
      const valid = new Set(next.map(item => item.id))
      for (const id of Object.keys(appIcons.value)) {
        if (!valid.has(id)) delete appIcons.value[id]
      }
      localApps.value = next
    }
  } catch (failure) {
    if (revision === appsRevision) {
      appsFresh = false
      appsError.value = reason(failure)
    }
  } finally {
    if (revision === appsRevision) appsLoading.value = false
  }
}
watch(() => query.value.trim(), trimmed => {
  if (trimmed && !appsFresh && !appsLoading.value) {
    void refreshApps()
  }
})
async function refresh() {
  const revision = ++listRevision
  catalogReady = packages.list().then(next => {
    if (revision === listRevision) plugins.value = next
  }).catch(failure => {
    if (revision === listRevision) error.value = reason(failure)
  }).finally(() => {
    if (revision === listRevision) loaded.value = true
  })
  await Promise.all([
    catalogReady,
    desktop.launcherState().then(history => {
      if (revision !== listRevision) return
      if (history.ok) state.value = history.data
      else {
        state.value.connected = false
        error.value = history.error
      }
    }),
  ])
}
async function shown(firstOpen = false) {
  if (busy.value) return
  const revision = ++generation
  clipboardPending = true
  allowAutoOpen = true
  queuedEnter = false
  query.value = ''; suggested.value = ''; menu.value = undefined; selected.value = ''; error.value = ''
  appsFresh = false
  appsError.value = ''
  void refresh()
  if (firstOpen) await desktop.launcherReady()
  await nextTick()
  if (revision !== generation) return
  if (body.value) body.value.scrollTop = 0
  if (allowAutoOpen) search.value?.focus()
  const result = await desktop.readClipboard()
  if (revision !== generation) return
  const address = result.ok ? result.data.trim() : undefined
  if (result.ok && address !== lastAutoOpened) lastAutoOpened = undefined
  // A catalog update may supersede the one started by this invocation.
  while (revision === generation && clipboardPending) {
    const catalog = catalogReady
    await catalog
    if (catalog === catalogReady) break
  }
  if (revision !== generation || !clipboardPending) return
  const searchActive = document.activeElement === search.value && document.hasFocus()
  const shouldAutoOpen = allowAutoOpen && searchActive
  const shouldOpen = queuedEnter && searchActive
  cancelClipboard()
  if (result.ok && result.data.length <= 1_048_576) suggested.value = result.data
  if (shouldAutoOpen && imageMatch.value && address && address !== lastAutoOpened) {
    lastAutoOpened = address
    open(toTile(imageMatch.value, 'input', suggested.value))
    return
  }
  if (shouldOpen) openSelection()
}
function cancelClipboard() {
  clipboardPending = false
  skipAutoOpen()
}
function skipAutoOpen() {
  allowAutoOpen = false
  queuedEnter = false
}
function edited() {
  cancelClipboard()
  suggested.value = ''; selected.value = ''; menu.value = undefined
}
function hide() { edited(); void desktop.hide() }
async function run(operation: () => Promise<unknown>) {
  if (busy.value) return
  cancelClipboard()
  busy.value = true; menu.value = undefined; error.value = ''
  try { await operation() } catch (failure) { error.value = reason(failure) }
  finally { busy.value = false }
}
function open(tile: Tile, detached = false) {
  if ('app' in tile) {
    void run(() => installedApps.open(tile.app.id))
    return
  }
  void run(() => tile.entry ? packages.open(tile.entry, tile.input, detached) : packages.management(`plugin:${tile.plugin.manifest.id}`))
}
function openSelection() {
  const tile = tiles.value.find(item => item.key === selection.value) ?? tiles.value[0]
  if (tile) open(tile)
}
function pin(tile: PluginTile) {
  if (!tile.entry) return
  const entry = tile.entry
  void run(async () => {
    const legacy = state.value.favorites.includes(entry.plugin.manifest.id) && legacyEntry(entry.plugin.manifest.id)?.key === entry.key
    unwrap(await desktop.favorite(legacy ? entry.plugin.manifest.id : entry.key, !saved(entry)))
    await refresh()
  })
}
function context(tile: Tile, event: MouseEvent) {
  skipAutoOpen()
  if ('app' in tile || !tile.entry) return
  selected.value = tile.key
  const current = { tile, x: event.clientX, y: event.clientY }
  menu.value = current
  void nextTick(() => {
    if (menu.value !== current || !shell.value || !menuElement.value) return
    const bounds = shell.value.getBoundingClientRect()
    const { offsetWidth, offsetHeight } = menuElement.value
    menu.value = {
      tile,
      x: Math.max(bounds.left + 8, Math.min(current.x, bounds.right - offsetWidth - 8)),
      y: Math.max(bounds.top + 8, Math.min(current.y, bounds.bottom - offsetHeight - 8)),
    }
    menuElement.value.querySelector<HTMLButtonElement>('button:not(:disabled)')?.focus({ preventScroll: true })
  })
}
function management(page?: string) { void run(() => packages.management(page)) }
function keydown(event: KeyboardEvent) {
  if (event.isComposing) return
  if (event.key === 'Escape') {
    event.preventDefault()
    if (menu.value) { menu.value = undefined; search.value?.focus() }
    else if (query.value || clipboardMatch.value) { query.value = ''; edited(); search.value?.focus() }
    else hide()
    return
  }
  if (menu.value) return
  if (event.key === 'Enter') {
    const fromSearch = event.target === search.value
    if (!fromSearch && !(event.target as HTMLElement)?.classList.contains('launch-tile')) return
    event.preventDefault()
    if (event.repeat || busy.value) return
    if (fromSearch && clipboardPending) queuedEnter = true
    else openSelection()
    return
  }
  if (!['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(event.key)) return
  if (!selected.value && ['ArrowLeft', 'ArrowRight'].includes(event.key) && event.target === search.value) return
  skipAutoOpen()
  if (!tiles.value.length || busy.value) return
  const buttons = Array.from(document.querySelectorAll<HTMLButtonElement>('.launch-tile'))
  const current = buttons.findIndex(button => button.dataset.tile === selection.value)
  event.preventDefault()
  let target = buttons[0]
  if (current >= 0) {
    if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') target = buttons[current + (event.key === 'ArrowLeft' ? -1 : 1)] ?? buttons[current]
    else {
      const rect = buttons[current].getBoundingClientRect()
      const down = event.key === 'ArrowDown'
      const candidates = buttons.filter(button => down ? button.getBoundingClientRect().top > rect.top + 10 : button.getBoundingClientRect().top < rect.top - 10)
      candidates.sort((a,b) => Math.abs(a.getBoundingClientRect().top - rect.top) - Math.abs(b.getBoundingClientRect().top - rect.top) || Math.abs(a.getBoundingClientRect().left - rect.left) - Math.abs(b.getBoundingClientRect().left - rect.left))
      if (!candidates.length && !down) { selected.value = ''; search.value?.focus(); return }
      target = candidates[0] ?? buttons[current]
    }
  }
  selected.value = target.dataset.tile ?? ''
  target.focus()
}
onMounted(() => {
  stops.push(
    desktop.onLauncherShown(() => void shown()),
    desktop.onWindowActivity(active => {
      if (!active) {
        cancelClipboard()
        if (Object.keys(appIcons.value).length > 32) appIcons.value = {}
      }
    }),
    desktop.onChanged(() => void refresh()),
  )
  void shown(true)
})
onUnmounted(() => { generation++; listRevision++; appsRevision++; stops.forEach(stop => stop()) })
</script>

<template>
  <div class="launch-stage" @click.self="hide">
    <main ref="shell" class="launch-shell" aria-label="WorkTool 启动器" @keydown="keydown" @pointerdown.capture="($event.target as Element).closest('button') && cancelClipboard()">
      <header class="launch-search" @click="menu = undefined">
        <BrandMark />
        <div class="launch-search-field">
          <div v-if="clipboardPreview" class="launch-clipboard-preview" aria-label="剪贴板内容摘要">
            <Clipboard :size="15" aria-hidden="true" />
            <span>{{ clipboardPreview }}</span>
          </div>
          <Search :size="19" aria-hidden="true" />
          <input ref="search" v-model="query" aria-label="搜索功能或本机应用" :placeholder="clipboardPreview ? '筛选功能或本机应用' : '搜索功能、本机应用或粘贴内容'" autocomplete="off" spellcheck="false" @input="edited" @compositionstart="edited" @blur="skipAutoOpen" />
          <button v-if="query || clipboardMatch" class="icon-button" title="清除内容" aria-label="清除内容" @click="query = ''; edited(); search?.focus()"><X :size="16" /></button>
        </div>
        <div class="launch-actions">
          <button class="icon-button" title="插件中心" aria-label="插件中心" @click="management()"><Blocks :size="18" /></button>
          <button class="icon-button" title="设置" aria-label="设置" @click="management('settings')"><Settings2 :size="18" /></button>
        </div>
      </header>
      <div ref="body" class="launch-body" @click="menu = undefined">
        <p v-if="!loaded" class="quiet" role="status">正在读取插件…</p>
        <p v-else-if="!tiles.length && query.trim() && !appsLoading && !appsError" class="quiet">没有找到相关功能或本机应用</p>
        <p v-else-if="!tiles.length && !query.trim() && !error" class="quiet">暂无可用插件</p>
        <section v-for="group in groups" :key="group.title" class="launch-group">
          <h2>{{ group.title }}</h2>
          <div class="launch-grid">
            <button v-for="tile in group.tiles" :key="tile.key" class="launch-tile" :class="{ selected: selection === tile.key }" :data-tile="tile.key" :title="'app' in tile ? tile.label : tile.plugin.manifest.description" :disabled="busy" @focus="cancelClipboard(); selected = tile.key" @click.stop="open(tile)" @contextmenu.prevent.stop="context(tile, $event)">
              <template v-if="'app' in tile">
                <img v-if="appIcons[tile.app.id]" class="launch-app-image" :src="appIcons[tile.app.id] ?? undefined" alt="" width="40" height="40" draggable="false" @error="appIcons[tile.app.id] = null" />
                <span v-else class="launch-app-icon"><AppWindow :size="20" aria-hidden="true" /></span>
              </template>
              <PluginIcon v-else :id="tile.plugin.manifest.id" :src="tile.plugin.iconUrl" />
              <i v-if="tile.key.startsWith('pin:')" class="pin-dot" aria-hidden="true" />
              <span>{{ tile.label }}</span>
            </button>
          </div>
        </section>
        <p v-if="query.trim() && appsLoading && !appTiles.length" class="quiet" role="status">正在读取本机应用…</p>
        <p v-if="query.trim() && appsError" class="quiet" role="status">{{ appsError }} <button class="text-button" @click="refreshApps">重试</button></p>
      </div>
      <footer class="launch-footer">
        <span v-if="error" role="alert" class="status-error">{{ error }}</span>
        <template v-else>
          <span class="launch-brand"><i class="status-dot pulse" />WorkTool</span>
          <div class="launch-shortcuts"><span><kbd>↑</kbd><kbd>↓</kbd> 选中</span><span><kbd>↵</kbd> 打开</span><span><kbd>Esc</kbd> 返回</span></div>
        </template>
      </footer>
      <div v-if="menu" ref="menuElement" class="context-menu launch-menu" role="group" aria-label="功能操作" :style="{ left: `${menu.x}px`, top: `${menu.y}px` }">
        <button :disabled="!state.connected" @click="pin(menu.tile)"><Pin :size="14" />{{ menu.tile.entry && saved(menu.tile.entry) ? '取消固定' : '固定功能' }}</button>
        <button @click="open(menu.tile, true)"><ExternalLink :size="14" />打开独立窗口</button>
      </div>
    </main>
  </div>
</template>

<style scoped>
.launch-clipboard-preview {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  max-width: min(42%, 230px);
  padding: 5px 9px;
  border-radius: 8px;
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  color: var(--accent);
  font-family: var(--font-mono);
  font-size: 11.5px;
  flex-shrink: 0;
}
.launch-clipboard-preview span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

.launch-app-image { object-fit: contain; }
.launch-app-icon { display: grid; place-items: center; width: 40px; height: 40px; border-radius: 11px; background: var(--bg-muted); }
</style>
