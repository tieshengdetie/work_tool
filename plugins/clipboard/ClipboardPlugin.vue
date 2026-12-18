<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowReactive, watch } from 'vue'
import { ChevronDown, Clipboard, Copy, File, Image as Picture, Search, Settings2, Star, Text, Trash2, X } from '@lucide/vue'
import { subscribe } from '../sdk'
import { call, defaults, type Action, type Category, type Detail, type Entry, type Listing, type Preferences } from './api'

const filters: { id: Category; text: string }[] = [
  {id:'all', text:'全部'}, {id:'text', text:'文本'}, {id:'image', text:'图像'},
  {id:'files', text:'文件'}, {id:'starred', text:'收藏'},
]
const icons = {text: Text, image: Picture, files: File}
const dateFormat = new Intl.DateTimeFormat('zh-CN', {month:'numeric', day:'numeric', hour:'2-digit', minute:'2-digit'})
const rows = ref<Entry[]>([])
const preferences = ref<Preferences>({...defaults})
const query = ref(''), category = ref<Category>('all'), search = ref<HTMLInputElement>()
const selected = ref<string[]>([]), active = ref(''), anchor = ref('')
const expanded = ref(''), detail = ref<Detail>(), detailLoading = ref(false)
const thumbnails = shallowReactive(new Map<string, string | null>())
const pending = ref(false), more = ref(false), busy = ref(false)
const failure = ref(''), status = ref(''), recordingError = ref('')
const confirmation = ref(false)
const menu = ref<{x:number;y:number}>()
const menuButton = ref<HTMLButtonElement>()
const scroller = ref<HTMLElement>()
const shell = ref<HTMLElement>()
const stops: (() => void)[] = []
let revision = 0, detailRevision = 0
let timer: ReturnType<typeof setTimeout>
let dragStart: {x:number;y:number;pointer:number} | undefined
let stopCurrentClick = false
let thumbnailObserver: IntersectionObserver | undefined
let loadingThumbnails = false
const visibleImages = new Set<string>()

const selection = computed(() => selected.value.flatMap(id => rows.value.find(row => row.id === id) ?? []))
const allStarred = computed(() => selection.value.length > 0 && selection.value.every(row => row.starred))
const restricted = computed(() => {
  const kinds = new Set(selection.value.map(row => row.kind))
  if (kinds.size > 1) return '混合类型请分别复制、粘贴或拖出'
  if (kinds.has('image') && selection.value.length > 1) return '复制、粘贴或拖出图像时请只选择一张'
  return ''
})
const actionable = computed(() => selected.value.length > 0 && !restricted.value && !busy.value)
const draggable = computed(() => actionable.value && selection.value[0]?.kind !== 'text')

async function refresh(reset = false, append = false): Promise<void> {
  const request = ++revision
  const offset = append ? rows.value.length : 0
  const targetCount = append ? offset + 100 : reset ? 100 : Math.max(rows.value.length, 100)
  pending.value = true
  try {
    const received: Entry[] = []
    let result: Listing
    do {
      result = await call<Listing>('list', {category: category.value, query: query.value, offset: offset + received.length})
      if (request !== revision) return
      received.push(...result.entries)
    } while (result.entries.length === 100 && offset + received.length < targetCount)
    const nextRows = append ? [...rows.value, ...received.filter(row => !rows.value.some(item => item.id === row.id))] : received
    rows.value = nextRows
    preferences.value = result.preferences
    recordingError.value = result.error
    more.value = result.entries.length === 100
    if (!reset) selected.value = selected.value.filter(id => nextRows.some(row => row.id === id))
    if (!nextRows.some(row => row.id === active.value)) active.value = nextRows[0]?.id ?? ''
    if (!nextRows.some(row => row.id === expanded.value)) expanded.value = ''
  } catch (error) {
    if (request === revision) failure.value = error instanceof Error ? error.message : '无法读取剪贴板历史'
  } finally {
    if (request === revision) pending.value = false
  }
}

watch([query, category], () => {
  revision++
  clearTimeout(timer)
  selected.value = []
  active.value = ''
  anchor.value = ''
  expanded.value = ''
  rows.value = []
  more.value = false
  menu.value = undefined
  scroller.value?.scrollTo(0, 0)
  pending.value = true
  timer = setTimeout(() => void refresh(true), 110)
})
watch(expanded, id => {
  const request = ++detailRevision
  detail.value = undefined
  detailLoading.value = Boolean(id)
  if (!id) return
  void call<Detail>('detail', {id}).then(value => {
    if (request === detailRevision) detail.value = value
  }).catch(error => {
    if (request === detailRevision) failure.value = error instanceof Error ? error.message : '无法读取条目'
  }).finally(() => {
    if (request === detailRevision) detailLoading.value = false
  })
})

async function loadVisibleThumbnails() {
  if (loadingThumbnails) return
  loadingThumbnails = true
  try {
    while (thumbnailObserver) {
      const ids = Array.from(visibleImages).filter(id => !thumbnails.has(id)).slice(0, 4)
      if (!ids.length) break
      const result = await call<Record<string, string>>('thumbnails', {ids})
        .catch((): Record<string, string> => ({}))
      if (!thumbnailObserver) break
      for (const id of ids) thumbnails.set(id, result[id] ?? null)
      for (const id of thumbnails.keys()) {
        if (thumbnails.size <= 160) break
        if (!visibleImages.has(id)) thumbnails.delete(id)
      }
    }
  } finally {
    loadingThumbnails = false
  }
}

watch(rows, () => {
  const list = scroller.value
  if (!list) return
  thumbnailObserver?.disconnect()
  visibleImages.clear()
  const observer = new IntersectionObserver(entries => {
    if (thumbnailObserver !== observer) return
    for (const entry of entries) {
      const id = (entry.target as HTMLElement).dataset.imageId
      if (!id) continue
      if (entry.isIntersecting) visibleImages.add(id)
      else visibleImages.delete(id)
    }
    void loadVisibleThumbnails()
  }, {root:list, rootMargin:'80px 0px'})
  thumbnailObserver = observer
  list.querySelectorAll('[data-image-id]').forEach(element => observer.observe(element))
}, {flush:'post'})

async function run(operation: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  failure.value = ''; status.value = ''; menu.value = undefined
  try { await operation() }
  catch (error) { failure.value = error instanceof Error ? error.message : '剪贴板操作失败' }
  finally { busy.value = false }
}

function select(id: string, range = false, toggle = false) {
  active.value = id
  if (range && anchor.value) {
    const start = rows.value.findIndex(row => row.id === anchor.value)
    const end = rows.value.findIndex(row => row.id === id)
    if (start >= 0 && end >= 0) {
      const step = end < start ? -1 : 1
      const items: string[] = []
      for (let index = start; index !== end + step; index += step) items.push(rows.value[index].id)
      selected.value = [...new Set([...selected.value, ...items])]
      return
    }
  }
  selected.value = toggle
    ? selected.value.includes(id) ? selected.value.filter(key => key !== id) : [...selected.value, id]
    : [id]
  anchor.value = id
}

function activateRow(row: Entry, event: MouseEvent) {
  if (event.detail > 1 || stopCurrentClick) return
  if (!event.shiftKey && !event.ctrlKey && !event.metaKey && selected.value.length > 1 && selected.value.includes(row.id)) {
    active.value = row.id
    return
  }
  select(row.id, event.shiftKey, event.ctrlKey || event.metaKey)
}
function context(event: MouseEvent, row: Entry) {
  if (!selected.value.includes(row.id)) select(row.id)
  menu.value = {x:Math.max(8, Math.min(event.clientX, window.innerWidth - 170)),
    y:Math.max(8, Math.min(event.clientY, window.innerHeight - 170))}
  void nextTick(() => menuButton.value?.focus())
}
function ensureSelection() {
  if (!selected.value.length && active.value) select(active.value)
}
function perform(action: Action) {
  ensureSelection()
  if (!actionable.value) return
  const ids = [...selected.value]
  void run(async () => {
    const result = await call<{notice?: string}>(action, {ids})
    status.value = result.notice ?? ''
  })
}
function doubleClick(row: Entry) {
  if (!selected.value.includes(row.id)) select(row.id)
  perform(preferences.value.doubleClick)
}
function star() {
  ensureSelection()
  const ids = [...selected.value], value = !allStarred.value
  if (ids.length) void run(() => call<void>('star', {ids, value}))
}
function askRemove() {
  ensureSelection()
  if (selected.value.length) { menu.value = undefined; confirmation.value = true }
}
function confirmRemoval() {
  confirmation.value = false
  void run(async () => {
    await call('remove', {ids: [...selected.value]})
    selected.value = []; anchor.value = ''
  })
}
function settings() {
  void run(() => call<void>('settings'))
}
function togglePreview(id: string) {
  expanded.value = expanded.value === id ? '' : id
}
function toggleRecording() {
  void run(() => call<void>('preferences', {preferences: {recording: !preferences.value.recording}}))
}
function moveActive(delta: number, range: boolean) {
  const index = rows.value.findIndex(row => row.id === active.value)
  const row = rows.value[Math.min(rows.value.length - 1, Math.max(0, selected.value.length ? index + delta : index))]
  if (!row) return
  select(row.id, range)
  void nextTick(() => {
    const button = document.getElementById('clipboard-' + row.id)
    button?.focus({preventScroll:true})
    button?.scrollIntoView({block:'nearest'})
  })
}
function keydown(event: KeyboardEvent) {
  if (event.isComposing || event.defaultPrevented || event.keyCode === 229) return
  const target = event.target as HTMLElement
  if (event.key === 'Escape') {
    event.preventDefault()
    if (menu.value) menu.value = undefined
    else if (confirmation.value) confirmation.value = false
    else if (expanded.value) {
      const id = expanded.value
      expanded.value = ''
      document.getElementById('clipboard-toggle-' + id)?.focus({preventScroll:true})
    }
    else if (query.value) { query.value = ''; search.value?.focus() }
    else void run(() => call<void>('close'))
    return
  }
  if (confirmation.value || menu.value) return
  const editing = target.matches('input:not([type=checkbox]), textarea, select, [contenteditable=true]')
  if (editing) {
    if (target === search.value && ['ArrowDown', 'ArrowUp'].includes(event.key)) {
      event.preventDefault(); moveActive(event.key === 'ArrowDown' ? 1 : -1, event.shiftKey)
    }
    return
  }
  const rowTarget = target.closest('[data-history-row]')
  if (event.key === '/' && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault(); search.value?.focus(); return
  }
  if (/^[a-z0-9]$/i.test(event.key) && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault(); query.value += event.key; search.value?.focus(); return
  }
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'c') {
    if (window.getSelection()?.toString()) return
    event.preventDefault(); perform('copy'); return
  }
  if (!rowTarget && target.closest('button, input, a')) return
  if (target.closest('.row-toggle') && (event.key === 'Enter' || event.key === ' ')) return
  switch (event.key) {
    case 'ArrowDown':
    case 'ArrowUp':
      event.preventDefault(); moveActive(event.key === 'ArrowDown' ? 1 : -1, event.shiftKey); break
    case ' ':
      if (target.matches('input[type=checkbox]')) return
      event.preventDefault()
      if (active.value) select(active.value, false, true)
      break
    case 'Enter': event.preventDefault(); perform(preferences.value.enter); break
    case 'Delete': event.preventDefault(); askRemove(); break
  }
}
function beginDrag(event: PointerEvent) {
  if (event.button !== 0 || !draggable.value) return
  stopCurrentClick = false
  dragStart = {x:event.clientX, y:event.clientY, pointer:event.pointerId}
  const handle = event.currentTarget as HTMLElement
  handle.setPointerCapture(event.pointerId)
}
function moveDrag(event: PointerEvent) {
  if (!dragStart || dragStart.pointer !== event.pointerId || !(event.buttons & 1) || Math.hypot(event.clientX - dragStart.x, event.clientY - dragStart.y) < 7) return
  dragStart = undefined
  stopCurrentClick = true
  void run(() => call<void>('drag', {ids: [...selected.value]}))
}
function endDrag() { dragStart = undefined; stopCurrentClick = false }

onMounted(() => {
  stops.push(subscribe('clipboard:changed', () => { clearTimeout(timer); timer = setTimeout(() => void refresh(), 70) }))
  shell.value?.focus({preventScroll:true})
  void refresh()
})
onUnmounted(() => {
  clearTimeout(timer)
  revision++
  detailRevision++
  thumbnailObserver?.disconnect()
  thumbnailObserver = undefined
  stops.forEach(stop => stop())
})
</script>

<template>
  <main ref="shell" tabindex="-1" class="clip-shell" @keydown="keydown" @click.self="menu = undefined">
    <div class="clip-top">
      <header class="clip-header">
      <div class="title"><Clipboard :size="21" /><h1>剪贴板</h1></div>
      <button class="badge" :class="{'badge-emerald':preferences.recording}" :disabled="busy" @click="toggleRecording">
        <span class="status-dot" :class="{ pulse: preferences.recording }"></span>{{ preferences.recording ? '正在记录' : '开启记录' }}
      </button>
      <button class="icon-button" title="剪贴板设置" aria-label="剪贴板设置" @click="settings"><Settings2 :size="18" /></button>
    </header>
      <div class="search-box"><Search :size="18" /><input ref="search" v-model="query" aria-label="搜索剪贴板历史" placeholder="搜索文本、文件名或路径" autocomplete="off" maxlength="1024" /><button v-if="query" class="icon-button" aria-label="清空搜索" @click="query = ''; search?.focus()"><X :size="16" /></button></div>
      <nav class="clip-filters segmented" aria-label="历史分类">
        <button v-for="filter in filters" :key="filter.id" :aria-pressed="filter.id === category" @click="category = filter.id">{{ filter.text }}</button>
      </nav>
    </div>
      <div class="clip-body" @click.self="menu = undefined">
        <section ref="scroller" class="clip-list" aria-label="历史记录" :aria-busy="pending">
          <p v-if="pending && !rows.length" class="empty">正在读取历史…</p>
          <p v-else-if="!rows.length" class="empty">{{ query ? '未找到匹配条目' : category === 'starred' ? '还没有收藏' : preferences.recording ? '复制文本、图片或文件后，记录会显示在这里。' : '开启记录后，剪贴板内容会保存到本机。' }}</p>
          <ul v-else>
            <li v-for="row in rows" :key="row.id" data-history-row class="clip-row" :class="{focused: active === row.id, selected: selected.includes(row.id)}" @contextmenu.prevent="context($event, row)">
              <div class="row-header">
                <input type="checkbox" :checked="selected.includes(row.id)" :aria-label="'勾选 ' + row.title" @click.stop="select(row.id, $event.shiftKey, true)" />
                <button :id="'clipboard-' + row.id" class="row-content" :aria-pressed="selected.includes(row.id)"
                  @click="activateRow(row, $event)" @dblclick="doubleClick(row)">
                  <span v-if="row.kind === 'image'" class="image-thumbnail" :data-image-id="row.id">
                    <img v-if="thumbnails.get(row.id)" :src="thumbnails.get(row.id) ?? undefined" alt="图像缩略图" draggable="false" />
                    <Picture v-else :size="18" aria-hidden="true" />
                  </span>
                  <span v-else class="kind" :data-kind="row.kind"><component :is="icons[row.kind]" :size="17" /></span>
                  <span class="row-title"><strong>{{ row.title }}</strong><small>{{ dateFormat.format(row.time) }} · {{ row.kind === 'image' ? row.width + ' × ' + row.height : row.count + (row.kind === 'text' ? ' 字符' : ' 项') }}</small></span>
                  <Star v-if="row.starred" class="star" :size="15" fill="currentColor" aria-label="已收藏" />
                </button>
                <button :id="'clipboard-toggle-' + row.id" class="icon-button row-toggle" :aria-expanded="expanded === row.id"
                  :aria-label="expanded === row.id ? '收起条目' : '展开条目'" :title="expanded === row.id ? '收起条目' : '展开条目'"
                  @click="togglePreview(row.id)"><ChevronDown :size="17" /></button>
              </div>
              <div v-if="expanded === row.id" class="row-detail" role="region" aria-label="条目内容">
                <p v-if="detailLoading" class="empty" role="status">正在读取条目…</p>
                <pre v-else-if="detail?.text !== undefined" class="detail-text">{{ detail.text }}</pre>
                <img v-else-if="detail?.image" class="preview-image" :src="detail.image" alt="剪贴板图像" />
                <ul v-else-if="detail?.paths" class="files"><li v-for="path in detail.paths" :key="path" :class="{missing: detail.missing?.includes(path)}">{{ path }}<small v-if="detail.missing?.includes(path)">已移动、删除或不可访问</small></li></ul>
              </div>
            </li>
          </ul>
          <button v-if="more" class="clip-load" :disabled="pending" @click="refresh(false, true)">加载更多</button>
        </section>
      </div>
      <div v-if="failure || recordingError" class="inline-message clip-message error" role="alert">{{ failure || recordingError }}</div>
      <div v-else-if="status || restricted" class="inline-message clip-message" role="status">{{ status || restricted }}</div>
      <footer class="clip-footer">
        <span>{{ selected.length ? '已选 ' + selected.length + ' 项' : '' }}</span>
        <button class="icon-button" :disabled="!selected.length || busy" :title="allStarred ? '取消收藏' : '收藏'" :aria-label="allStarred ? '取消收藏' : '收藏'" @click="star"><Star :size="17" :fill="allStarred ? 'currentColor' : 'none'" /></button>
        <button class="icon-button" :disabled="!selected.length || busy" aria-label="删除选中条目" title="删除选中条目" @click="askRemove"><Trash2 :size="17" /></button>
        <button class="button secondary" :disabled="!actionable" @click="perform('copy')"><Copy :size="15" />复制</button>
        <button class="button primary" :disabled="!actionable" @click="perform('paste')">粘贴</button>
        <button v-if="draggable" class="button secondary drag" @pointerdown="beginDrag" @pointermove="moveDrag" @pointerup="endDrag" @pointercancel="endDrag" @lostpointercapture="endDrag">按住拖出</button>
      </footer>
    <div v-if="menu" class="context-menu" role="group" aria-label="条目操作" :style="{left: menu.x + 'px', top: menu.y + 'px'}">
      <button ref="menuButton" :disabled="!actionable" @click="perform('copy')">复制</button>
      <button :disabled="!actionable" @click="perform('paste')">粘贴</button>
      <button @click="star">{{ allStarred ? '取消收藏' : '收藏' }}</button>
      <button class="danger" @click="askRemove">删除</button>
    </div>
    <div v-if="confirmation" class="modal-backdrop" @click.self="confirmation = false">
      <section class="modal-box" role="alertdialog" aria-modal="true" aria-label="确认删除">
        <h2 class="modal-head">删除选中条目？</h2>
        <div class="modal-foot"><button class="button secondary" @click="confirmation = false">取消</button><button class="button danger-solid" @click="confirmRemoval">确认</button></div>
      </section>
    </div>
  </main>
</template>
<style src="./clipboard.css"></style>
