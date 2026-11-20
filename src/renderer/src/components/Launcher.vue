<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { Settings2, X } from '@lucide/vue'
import { plugins } from '../../../shared/plugins'
import type { LauncherState } from '../../../shared/types'
import { desktop, unwrap } from '../api'
import { pageActive } from '../page-activity'
import LauncherTile from './LauncherTile.vue'
import { isClipboardJson, maxJsonBytes } from '../json-document'

const management = { id: 'management', name: '管理中心', description: '默认数据库、桌面与快捷键设置' }
const applications = [management, ...plugins]
const state = ref<LauncherState>({ connected: false, favorites: [], recent: [] })
const query = ref('')
const queryFromClipboard = ref(false)
const searchInput = ref<HTMLInputElement>()
const busy = ref(false)
const error = ref('')
const expandedRecent = ref(false)
const jsonMatched = computed(() => isClipboardJson(query.value))
const matched = computed(() => jsonMatched.value ? plugins.filter(plugin => plugin.id === 'json-tools') : applications.filter(app => !(queryFromClipboard.value && app.id === 'json-tools') && `${app.name} ${app.description}`.toLowerCase().includes(query.value.trim().toLowerCase())))
const recent = computed(() => state.value.recent.flatMap(id => applications.find(app => app.id === id) ?? []).slice(0, expandedRecent.value ? undefined : 9))
const pinned = computed(() => [management, ...plugins.filter(plugin => state.value.favorites.includes(plugin.id))])
let disposers: (() => void)[] = []
let loading = false
let clipboardRevision = 0
async function refresh(): Promise<void> {
  if (loading || !pageActive.value) return
  loading = true
  try { state.value = unwrap(await desktop.launcherState()); error.value = '' }
  catch (reason) { error.value = (reason as Error).message }
  finally { loading = false }
}
async function shown(): Promise<void> {
  const revision = ++clipboardRevision
  query.value = ''; queryFromClipboard.value = false; error.value = ''; expandedRecent.value = false
  await nextTick(); searchInput.value?.focus()
  void refresh()
  const result = await desktop.readClipboard()
  if (revision !== clipboardRevision) return
  if (result.ok && new TextEncoder().encode(result.data).length <= maxJsonBytes) {
    query.value = result.data; queryFromClipboard.value = true
    await nextTick(); searchInput.value?.select()
  }
}
function queryEdited(): void { clipboardRevision++; queryFromClipboard.value = false }
function clearQuery(): void { clipboardRevision++; query.value = ''; queryFromClipboard.value = false; searchInput.value?.focus() }
async function launch(id: string): Promise<void> {
  if (busy.value) return
  busy.value = true
  clipboardRevision++
  try { unwrap(await desktop.launchApplication(id, id === 'json-tools' && jsonMatched.value ? query.value : undefined)) }
  catch (reason) { error.value = (reason as Error).message }
  finally { busy.value = false }
}
async function pin(id: string): Promise<void> {
  if (busy.value || !state.value.connected) return
  busy.value = true
  try { unwrap(await desktop.favorite(id, !state.value.favorites.includes(id))); await refresh() }
  catch (reason) { error.value = (reason as Error).message }
  finally { busy.value = false }
}
function onKey(event: KeyboardEvent): void {
  if (event.isComposing) return
  if (event.key === 'Escape') {
    event.stopPropagation(); event.preventDefault()
    if (query.value) clearQuery(); else { clipboardRevision++; void desktop.hide() }
    return
  }
  if (event.target === searchInput.value && event.key === 'Enter') {
    event.preventDefault(); if (matched.value[0]) void launch(matched.value[0].id)
  }
  if (!['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp'].includes(event.key)) return
  const items = Array.from(document.querySelectorAll<HTMLButtonElement>('.launcher-item:not(:disabled)'))
  const index = items.indexOf(document.activeElement as HTMLButtonElement)
  if (index < 0 && event.key !== 'ArrowDown') return
  event.preventDefault()
  if (index < 0) { items[0]?.focus(); return }
  if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
    items[Math.max(0, Math.min(items.length - 1, index + (event.key === 'ArrowRight' ? 1 : -1)))]?.focus()
    return
  }
  const origin = items[index].getBoundingClientRect()
  const down = event.key === 'ArrowDown'
  const target = items.filter(item => {
    const rect = item.getBoundingClientRect()
    return down ? rect.top > origin.top + 10 : rect.top < origin.top - 10
  }).sort((a, b) => {
    const ar = a.getBoundingClientRect(), br = b.getBoundingClientRect()
    return Math.abs(ar.top - origin.top) - Math.abs(br.top - origin.top) || Math.abs(ar.left - origin.left) - Math.abs(br.left - origin.left)
  })[0]
  if (target) target.focus(); else if (!down) searchInput.value?.focus()
}
onMounted(async () => {
  disposers = [desktop.onLauncherShown(() => { void shown() }), desktop.onChanged(() => { void refresh() })]
  window.addEventListener('focus', refresh)
  await desktop.launcherReady()
  void shown()
})
onUnmounted(() => { clipboardRevision++; disposers.forEach(dispose => dispose()); window.removeEventListener('focus', refresh) })
</script>

<template>
  <main class="launcher-shell" aria-label="应用列表" @keydown="onKey">
    <header class="launcher-searchbar">
      <input ref="searchInput" v-model="query" :class="{ 'json-search': jsonMatched }" aria-label="搜索应用" placeholder="搜索应用，或粘贴 JSON" autocomplete="off" spellcheck="false" @input="queryEdited" />
      <button v-if="query" class="launcher-clear" aria-label="清空搜索" @click="clearQuery"><X :size="17" /></button>
      <button class="launcher-profile" aria-label="打开管理中心" title="管理中心" @click="launch('management')"><Settings2 :size="20" /></button>
      <button class="launcher-close" aria-label="收起应用列表" title="收起" @click="desktop.hide()"><X :size="16" /></button>
    </header>
    <div class="launcher-content">
      <template v-if="!query.trim()">
        <section class="launcher-section" aria-labelledby="launcher-recent">
          <header class="launcher-section-heading"><h2 id="launcher-recent">最近使用</h2><button v-if="state.recent.length > 9" @click="expandedRecent = !expandedRecent">{{ expandedRecent ? '收起' : `展开 (${state.recent.length})` }}</button></header>
          <div v-if="recent.length" class="launcher-grid"><LauncherTile v-for="app in recent" :key="app.id" v-bind="app" :pinned="state.favorites.includes(app.id)" :can-pin="state.connected" :busy="busy" @launch="launch" @pin="pin" /></div>
          <p v-else class="launcher-empty-recent">{{ state.connected ? '还没有使用记录，打开一个应用试试。' : '连接默认数据库后，可同步最近使用和固定应用。' }}<button v-if="!state.connected" @click="launch('management')">前往设置</button></p>
        </section>
        <section class="launcher-section" aria-labelledby="launcher-pinned">
          <header class="launcher-section-heading"><h2 id="launcher-pinned">已固定</h2></header>
          <div class="launcher-grid"><LauncherTile v-for="app in pinned" :key="app.id" v-bind="app" :pinned="true" :can-pin="state.connected" :busy="busy" @launch="launch" @pin="pin" /></div>
        </section>
        <section class="launcher-section" aria-labelledby="launcher-all">
          <header class="launcher-section-heading"><h2 id="launcher-all">全部应用</h2><span>{{ applications.length }} 个应用</span></header>
          <div class="launcher-grid"><LauncherTile v-for="app in applications" :key="app.id" v-bind="app" :pinned="state.favorites.includes(app.id)" :can-pin="state.connected" :busy="busy" @launch="launch" @pin="pin" /></div>
        </section>
      </template>
      <section v-else class="launcher-section" aria-labelledby="launcher-results">
        <header class="launcher-section-heading"><h2 id="launcher-results">{{ jsonMatched ? 'JSON 匹配结果' : '搜索结果' }}</h2><span>{{ jsonMatched ? '已识别 JSON · 按回车打开' : `${matched.length} 个应用` }}</span></header>
        <div v-if="matched.length" class="launcher-grid"><LauncherTile v-for="app in matched" :key="app.id" v-bind="app" :pinned="state.favorites.includes(app.id)" :can-pin="state.connected" :busy="busy" @launch="launch" @pin="pin" /></div>
        <p v-else class="launcher-no-results">没有找到相关应用，试试其他关键词。</p>
      </section>
    </div>
    <div v-if="error" class="launcher-error" role="status">{{ error }}<button aria-label="关闭提示" @click="error = ''"><X :size="14" /></button></div>
  </main>
</template>

<style>
html.launcher-root, .launcher-body, .launcher-body #app { background: transparent !important; overflow: hidden; }
.launcher-shell { height: 100vh; display: flex; flex-direction: column; overflow: hidden; background: #f4f4f4; border: 1px solid #bfc0c3; border-radius: 10px; color: #2c2c2e; font-family: "Microsoft YaHei UI", "PingFang SC", sans-serif; }
.launcher-searchbar { display: flex; align-items: center; gap: 10px; padding: 8px 10px 8px 7px; min-height: 57px; flex-shrink: 0; }
.launcher-searchbar input { flex: 1; min-width: 0; height: 39px; padding: 0; border: 0; border-radius: 0; background: transparent; font-size: 22px; font-weight: 300; line-height: 39px; }
.launcher-searchbar input::placeholder { color: #96979b; }
.launcher-searchbar input:focus { box-shadow: none; }
.launcher-searchbar input.json-search { font: 13px/39px Consolas, 'SFMono-Regular', monospace; text-overflow: ellipsis; }
.launcher-profile { width: 35px; height: 35px; display: grid; place-items: center; border-radius: 50%; color: #4b4e55; background: #e3e3e6; }
.launcher-profile:hover { background: #d9d9dd; }
.launcher-clear, .launcher-close { width: 23px; height: 29px; display: grid; place-items: center; color: #8b8b90; border-radius: 5px; padding: 0; }
.launcher-clear:hover, .launcher-close:hover { background: #e4e4e7; color: #45464b; }
.launcher-content { flex: 1; overflow: auto; padding: 0 6px 12px; scrollbar-width: thin; scrollbar-color: #ccc transparent; }
.launcher-section { margin-bottom: 12px; }
.launcher-section:last-child { margin-bottom: 0; }
.launcher-section-heading { display: flex; justify-content: space-between; align-items: center; min-height: 25px; padding: 0 5px 0 0; }
.launcher-section-heading h2 { font-size: 13px; font-weight: 600; line-height: 20px; }
.launcher-section-heading > span, .launcher-section-heading > button { color: #7d7e82; font-size: 12px; line-height: 20px; padding: 0; }
.launcher-section-heading > button:hover { color: #42454d; }
.launcher-grid { display: grid; grid-template-columns: repeat(9, minmax(0, 1fr)); align-items: start; }
.launcher-tile { position: relative; min-width: 0; border-radius: 8px; }
.launcher-item { display: flex; flex-direction: column; align-items: center; gap: 7px; width: 100%; height: 86px; padding: 9px 7px 5px; border-radius: 8px; text-align: center; }
.launcher-tile:hover, .launcher-tile:focus-within { background: #e5e5e7; }
.launcher-item:active { background: #dcdcdf; }
.launcher-item:focus-visible { outline-offset: -2px; }
.launcher-app-icon { display: grid; place-items: center; width: 32px; height: 32px; flex-shrink: 0; color: white; }
.launcher-app-icon.management-icon { background: #2e2f32; border-radius: 50%; }
.launcher-app-icon.tool-icon { background: #5473ee; border-radius: 4px; }
.launcher-item-name { font-size: 12px; line-height: 16px; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere; max-width: 76px; font-weight: 400; }
.launcher-pin { position: absolute; right: 4px; top: 3px; width: 20px; height: 20px; display: grid; place-items: center; border-radius: 4px; background: #f4f4f4; color: #787b84; opacity: 0; }
.launcher-tile:hover .launcher-pin, .launcher-tile:focus-within .launcher-pin { opacity: 1; }
.launcher-pin.pinned { color: #8a713c; }
.launcher-pin.pinned svg { fill: #d8c797; }
.launcher-pin:hover:not(:disabled) { background: #fff; }
.launcher-pin:disabled { opacity: 0; pointer-events: none; }
.launcher-empty-recent { min-height: 72px; display: flex; flex-wrap: wrap; align-items: center; align-content: center; gap: 7px; padding: 0 12px; color: #909196; font-size: 13px; line-height: 22px; }
.launcher-empty-recent button { padding: 0; font-size: 13px; color: #576dad; }
.launcher-empty-recent button:hover { text-decoration: underline; }
.launcher-no-results { color: #8b8d92; padding: 35px 12px; font-size: 14px; }
.launcher-error { position: absolute; left: 12px; right: 12px; bottom: 12px; display: flex; align-items: center; gap: 8px; justify-content: space-between; padding: 9px 11px; font-size: 13px; line-height: 20px; background: #fff; color: #995c51; border: 1px solid #e5d7d3; border-radius: 6px; box-shadow: 0 2px 9px #00000009; }
.launcher-error button { display: grid; place-items: center; padding: 3px; color: #8d807e; }
@media (max-width: 680px) { .launcher-grid { grid-template-columns: repeat(7, minmax(0, 1fr)); } }
@media (max-width: 540px) { .launcher-grid { grid-template-columns: repeat(6, minmax(0, 1fr)); } }
</style>
