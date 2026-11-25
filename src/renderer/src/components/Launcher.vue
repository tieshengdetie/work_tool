<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { AppWindow, Blocks, Command, Search, Settings2, X } from '@lucide/vue'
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
const loaded = ref(false), busy = ref(false), selected = ref('')
const historyLoaded = ref(false)
const menu = ref<{ tile: PluginTile; x: number; y: number }>()
const index = computed(() => entries(plugins.value))
const input = computed(() => query.value || suggested.value)
const contentMatches = computed(() => input.value ? inputMatches(index.value, input.value) : [])
const keywords = computed(() => query.value.trim() ? index.value.filter(entry => keywordMatch(entry, query.value)) : [])
const toTile = (entry: Entry, prefix: string, text?: string): PluginTile => ({ key: `${prefix}:${entry.key}`, label: entry.feature.name, plugin: entry.plugin, entry, input: text })
const appTiles = computed(() => searchInstalledApps(localApps.value, query.value).map(app => ({ key: `app:${app.id}`, label: app.name, app })))

watch(appTiles, (tiles, _, onCleanup) => {
  const ids = tiles.map(({ app }) => app.id).filter(id => appIcons.value[id] === undefined)
  if (!ids.length) return
  let cancelled = false
  const loadIcons = async () => {
    for (let start = 0; start < ids.length && !cancelled; start += APP_ICON_BATCH_SIZE) {
      const batch = ids.slice(start, start + APP_ICON_BATCH_SIZE)
      const icons = await installedApps.icons(batch).catch(() => ({} as Record<string, string>))
      if (cancelled) return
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
    ...(matching.tiles.length ? [matching] : []),
    { title: '最近使用', tiles: recent.value.map(entry => toTile(entry, 'recent')) },
    { title: '已固定', tiles: index.value.filter(saved).map(entry => toTile(entry, 'pin')) },
    { title: '已安装', tiles: plugins.value.filter(item => item.installed && item.enabled).flatMap(item => {
      const entry = legacyEntry(item.manifest.id); return entry ? [toTile(entry, 'installed')] : []
    }) },
    { title: '可安装', tiles: plugins.value.filter(item => !item.installed).map(plugin => ({ key: `catalog:${plugin.manifest.id}`, label: plugin.manifest.name, plugin })) },
  ]
})
const tiles = computed(() => groups.value.flatMap(group => group.tiles))
const stops: (() => void)[] = []
let generation = 0
let listRevision = 0
let appsRevision = 0
async function refreshApps() {
  const revision = ++appsRevision
  appsLoading.value = true
  appsError.value = ''
  try {
    const next = await installedApps.list()
    if (revision === appsRevision) {
      appIcons.value = {}
      localApps.value = next
    }
  } catch (failure) {
    if (revision === appsRevision) appsError.value = reason(failure)
  } finally {
    if (revision === appsRevision) appsLoading.value = false
  }
}
async function refresh() {
  const revision = ++listRevision
  await Promise.all([
    packages.list().then(next => {
      if (revision === listRevision) plugins.value = next
    }).catch(failure => {
      if (revision === listRevision) error.value = reason(failure)
    }).finally(() => {
      if (revision === listRevision) loaded.value = true
    }),
    desktop.launcherState().then(history => {
      if (revision !== listRevision) return
      if (history.ok) state.value = history.data
      else {
        state.value.connected = false
        error.value = history.error
      }
      historyLoaded.value = true
    }),
  ])
}
async function shown(refreshData = true) {
  const revision = ++generation
  query.value = ''; suggested.value = ''; menu.value = undefined; selected.value = ''
  await nextTick(); search.value?.focus()
  if (refreshData) {
    error.value = ''
    void refresh()
  }
  void refreshApps()
  const result = await desktop.readClipboard()
  if (revision === generation && result.ok && result.data.length <= 1_048_576) suggested.value = result.data
}
function edited() { generation++; suggested.value = ''; selected.value = ''; menu.value = undefined }
async function run(operation: () => Promise<unknown>) {
  if (busy.value) return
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
  if ('app' in tile || !tile.entry) return
  selected.value = tile.key
  menu.value = { tile, x: Math.min(event.clientX, window.innerWidth - 155), y: Math.min(event.clientY, window.innerHeight - 88) }
  void nextTick(() => document.querySelector<HTMLButtonElement>('.launch-menu button')?.focus())
}
function management(page?: string) { void run(() => packages.management(page)) }
function keydown(event: KeyboardEvent) {
  if (event.isComposing) return
  if (event.key === 'Escape') {
    event.preventDefault()
    if (menu.value) { menu.value = undefined; search.value?.focus() }
    else if (query.value || contentMatches.value.length) { query.value = ''; edited(); search.value?.focus() }
    else void desktop.hide()
    return
  }
  if (menu.value || !tiles.value.length) return
  if (event.key === 'Enter' && (event.target === search.value || selected.value)) {
    const tile = tiles.value.find(item => item.key === selected.value) ?? tiles.value[0]
    if (event.target !== search.value && !(event.target as HTMLElement)?.classList.contains('launch-tile')) return
    event.preventDefault(); open(tile); return
  }
  if (!['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(event.key)) return
  const buttons = Array.from(document.querySelectorAll<HTMLButtonElement>('.launch-tile'))
  const current = buttons.findIndex(button => button.dataset.tile === selected.value)
  if (current === -1 && ['ArrowLeft', 'ArrowRight'].includes(event.key) && event.target === search.value) return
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
onMounted(async () => {
  stops.push(desktop.onLauncherShown(() => void shown()), desktop.onChanged(() => void refresh()))
  void refresh()
  await desktop.launcherReady()
  void shown(false)
})
onUnmounted(() => { generation++; listRevision++; appsRevision++; stops.forEach(stop => stop()) })
</script>

<template>
  <main class="launch-shell" aria-label="WorkTool 启动器" @keydown="keydown" @click.self="menu = undefined">
    <header class="launch-search" @click="menu = undefined">
      <span class="wt-symbol" aria-hidden="true"><Command :size="22" /></span>
      <Search :size="19" class="muted" />
      <input ref="search" v-model="query" aria-label="搜索功能或本机应用" placeholder="搜索功能、本机应用或粘贴内容" autocomplete="off" spellcheck="false" @input="edited" />
      <button v-if="query || contentMatches.length" class="icon-button" title="清除内容" aria-label="清除内容" @click="query = ''; edited(); search?.focus()"><X :size="17" /></button>
      <button class="icon-button" title="插件中心" aria-label="插件中心" @click="management()"><Blocks :size="19" /></button>
      <button class="icon-button" title="设置" aria-label="设置" @click="management('settings')"><Settings2 :size="19" /></button>
    </header>
    <div class="launch-body" @click="menu = undefined">
      <p v-if="!loaded" class="quiet" role="status">正在读取插件…</p>
      <p v-else-if="!tiles.length && query.trim() && !appsLoading && !appsError" class="quiet">没有找到相关功能或本机应用</p>
      <section v-for="group in groups" :key="group.title" class="launch-group">
        <h2>{{ group.title }}</h2>
        <div v-if="group.tiles.length" class="launch-grid">
          <button v-for="tile in group.tiles" :key="tile.key" class="launch-tile" :class="{ selected: selected === tile.key }" :data-tile="tile.key" :title="'app' in tile ? tile.label : tile.plugin.manifest.description" :disabled="busy" @focus="selected = tile.key" @click.stop="open(tile)" @contextmenu.prevent.stop="context(tile, $event)">
            <template v-if="'app' in tile">
              <img v-if="appIcons[tile.app.id]" class="launch-app-image" :src="appIcons[tile.app.id] ?? undefined" alt="" width="36" height="36" draggable="false" @error="appIcons[tile.app.id] = null" />
              <span v-else class="launch-app-icon"><AppWindow :size="20" aria-hidden="true" /></span>
            </template>
            <img v-else :src="tile.plugin.iconUrl" alt="" width="36" height="36" />
            <span>{{ tile.label }}</span>
          </button>
        </div>
        <p v-else-if="(group.title === '最近使用' || group.title === '已固定') && (!historyLoaded || !loaded)" class="quiet">正在读取使用记录…</p>
        <p v-else-if="loaded" class="quiet">{{ group.title === '已固定' ? '右键点击功能即可固定' : group.title === '最近使用' ? '暂无使用记录' : '暂无插件' }}</p>
      </section>
      <p v-if="query.trim() && appsLoading && !appTiles.length" class="quiet" role="status">正在读取本机应用…</p>
      <p v-if="query.trim() && appsError" class="quiet" role="status">{{ appsError }} <button class="text-button" @click="refreshApps">重试</button></p>
    </div>
    <footer class="launch-footer"><span>WorkTool</span><span v-if="error" role="alert" class="status-error">{{ error }}</span><span v-else><kbd>↑ ↓</kbd> 选中 <kbd>↵</kbd> 打开 <kbd>Esc</kbd> 返回</span></footer>
    <div v-if="menu" class="launch-menu" role="group" aria-label="功能操作" :style="{ left: `${menu.x}px`, top: `${menu.y}px` }">
      <button :disabled="!state.connected" @click="pin(menu.tile)">{{ menu.tile.entry && saved(menu.tile.entry) ? '取消固定' : '固定功能' }}</button>
      <button @click="open(menu.tile, true)">打开独立窗口</button>
    </div>
  </main>
</template>

<style scoped>
.launch-app-image { object-fit: contain; }
.launch-app-icon {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  border-radius: 8px;
  background: var(--wt-soft);
  color: var(--wt-accent);
}
</style>
