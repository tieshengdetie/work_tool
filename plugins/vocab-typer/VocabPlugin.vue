<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, reactive, ref } from 'vue'
import {
  advanceTypingCursor,
  calcRemainingDays,
  formatBytes,
  formatFinishDate,
  vocabApi,
  type ApkgInspection,
  type DeckSummary,
  type DeckType,
  type FieldMapping,
  type StudyWord,
  type VocabPreferences,
} from './vocab-api'
import {
  ERR_SOUND_OPTIONS,
  KEY_SOUND_OPTIONS,
  playBase64Mp3,
  playCompleteSound,
  playErrorSound,
  playKeySound,
  speakTts,
} from './audio'

const props = defineProps<{ feature?: string; input?: string | null; detached?: boolean }>()

type ViewId = 'learn' | 'decks' | 'mistakes' | 'settings'
const activeView = ref<ViewId>(props.feature === 'decks' ? 'decks' : 'learn')

const rainCanvas = ref<HTMLCanvasElement | null>(null)
const hiddenTyper = ref<HTMLInputElement | null>(null)

// 持久化的外观、音效与跟打设置
const prefs = reactive<Required<VocabPreferences>>({
  isLightMode: false,
  glassAlpha: 68,
  glassBlur: 7,
  keySoundProfile: 'qwerty_default',
  errSoundProfile: 'qwerty_beep',
  accentLang: 'en-US',
  autoSpeak: true,
  penaltyMode: 'reset',
  wordColorStyle: 'colorful',
  requireSpaceKey: true,
  activeDeckId: 'starter-core',
  learnMode: 'look',
  sidebarCollapsed: false,
})

const isWordFullscreen = ref(false)
const showExampleInListen = ref(false)
const showChoices = ref(false)
const showAudioText = ref(false)
const showSentenceAnalysis = ref(false)
const currentImageSrc = ref<string | null>(null)
const isExampleVisible = computed(() => prefs.learnMode !== 'listen' || showExampleInListen.value)
const activeDeckType = computed<DeckType>(() => currentDeck.value?.deckType ?? 'vocab')
const isClozeDeck = computed(() => activeDeckType.value === 'cloze' && Boolean(currentWord.value?.meta?.answer))
const isSentenceDeck = computed(() => activeDeckType.value === 'sentence')
const deckTypeLabel = (t?: DeckType) => (t === 'cloze' ? '语法填空' : t === 'sentence' ? '长难句' : '单词')
const importTargetFieldLabel = computed(() => {
  if (importModal.deckType === 'cloze') return '填空题干字段 (含 Cloze 标记)'
  if (importModal.deckType === 'sentence') return '英文长句字段'
  return '单词 / 短语字段'
})

const decks = ref<DeckSummary[]>([])
const mistakes = ref<StudyWord[]>([])
const srsMastered = ref(0)
const storageInfo = reactive({ path: '', defaultPath: '', sizeBytes: 0 })
const storagePathInput = ref('')
const migrateOnRelocate = ref(true)

const practiceQueue = ref<StudyWord[]>([])
const isMistakeMode = ref(false)
const wordIdx = ref(0)
const exampleIdx = ref(0)
const charIdx = ref(0)
const tempWrongChar = ref<string | null>(null)
const wordHadError = ref(false)
const wordHadPeek = ref(false)
const peeking = ref(false)
const showVocabNotes = ref(false)
const locked = ref(false)
const stageAnim = ref<'' | 'vt-shake' | 'vt-pop'>('')

// 会话实时遥测
const totalKeys = ref(0)
const rightKeys = ref(0)
const combo = ref(0)
let sessionStart: number | null = null

// 弹窗与提示
const toastMessage = ref('')
let toastTimer: ReturnType<typeof setTimeout> | null = null

const planModal = reactive<{
  open: boolean
  deckId: string
  deckName: string
  totalWords: number
  learnedWords: number
  dailyGoal: number
  order: 'seq' | 'random'
}>({
  open: false,
  deckId: '',
  deckName: '',
  totalWords: 0,
  learnedWords: 0,
  dailyGoal: 30,
  order: 'seq',
})

const importModal = reactive<{
  open: boolean
  busy: boolean
  inspection: ApkgInspection | null
  deckName: string
  deckType: DeckType
  dailyGoal: number
  order: 'seq' | 'random'
  mapping: FieldMapping
}>({
  open: false,
  busy: false,
  inspection: null,
  deckName: '',
  deckType: 'vocab',
  dailyGoal: 35,
  order: 'seq',
  mapping: {
    word: 0,
    phonetic: null,
    meaning: null,
    audio: null,
    exampleEn: null,
    exampleZh: null,
    rubric: null,
    choices: null,
    unit: null,
    category: null,
    image: null,
    audioText: null,
  },
})

function showToast(msg: string) {
  toastMessage.value = msg
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = setTimeout(() => {
    toastMessage.value = ''
  }, 3000)
}

const currentDeck = computed<DeckSummary | undefined>(() =>
  decks.value.find(d => d.id === prefs.activeDeckId) ?? decks.value[0],
)

const currentWord = computed<StudyWord | undefined>(() => practiceQueue.value[wordIdx.value])

const currentExample = computed(() => {
  const list = currentWord.value?.examples ?? []
  if (!list.length) return null
  return list[exampleIdx.value % list.length]
})

const highlightedExampleHtml = computed(() => {
  const ex = currentExample.value
  const w = currentWord.value
  if (!ex || !w) return ''
  const escapedText = ex.en
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
  const firstToken = w.word.split(' ')[0].replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  if (!firstToken) return escapedText
  const reg = new RegExp(`(\\b${firstToken}\\w*)`, 'gi')
  return escapedText.replace(
    reg,
    '<span style="color: var(--vt-accent); font-weight: 700; text-decoration: underline; text-underline-offset: 3px;">$1</span>',
  )
})

const rootStyleVars = computed(() => {
  const alpha = (prefs.glassAlpha / 100).toFixed(2)
  const sideAlpha = Math.min(0.95, prefs.glassAlpha / 100 + 0.06).toFixed(2)
  const pillAlpha = Math.max(0.18, prefs.glassAlpha / 100 - 0.16).toFixed(2)
  return {
    '--glass-alpha': alpha,
    '--sidebar-alpha': sideAlpha,
    '--pill-alpha': pillAlpha,
    '--glass-blur': `${prefs.glassBlur}px`,
  }
})

const wpm = computed(() => {
  if (!sessionStart || rightKeys.value <= 3) return 0
  const mins = Math.max((Date.now() - sessionStart) / 60000, 0.03)
  return Math.round(rightKeys.value / 5 / mins)
})

const accuracy = computed(() =>
  totalKeys.value === 0 ? 100 : Math.round((rightKeys.value / totalKeys.value) * 100),
)

const keySoundShortLabel = computed(
  () => KEY_SOUND_OPTIONS.find(o => o.id === prefs.keySoundProfile)?.short ?? '原版音效',
)

const colorStyleLabel = computed(() => {
  const map = { colorful: '元音炫彩', gradient: '流光渐变', classic: '纯净经典' }
  return map[prefs.wordColorStyle]
})

const sentenceBadges = computed(() => {
  const meta = currentWord.value?.meta
  if (!meta) return []
  const list: string[] = []
  const push = (val?: string) => {
    const t = val?.trim()
    if (t && !list.includes(t)) list.push(t)
  }
  if (meta.badges?.length) {
    for (const b of meta.badges) push(b)
  } else {
    push(meta.category)
    push(meta.unit)
  }
  return list
})

function applySnapshot(snap: Awaited<ReturnType<typeof vocabApi.snapshot>>, applyPrefs = false) {
  decks.value = snap.decks
  mistakes.value = snap.mistakes
  srsMastered.value = snap.srsMastered
  storageInfo.path = snap.storage.path
  storageInfo.defaultPath = snap.storage.defaultPath
  storageInfo.sizeBytes = snap.storage.sizeBytes
  storagePathInput.value = snap.storage.path

  if (applyPrefs && snap.settings) {
    Object.assign(prefs, snap.settings)
  }
  if (!decks.value.some(d => d.id === prefs.activeDeckId) && decks.value[0]) {
    prefs.activeDeckId = decks.value[0].id
  }
}

async function persistSettings() {
  try {
    await vocabApi.saveSettings({ ...prefs })
  } catch (err) {
    showToast((err as Error).message)
  }
}

async function loadQueue(mode: 'plan' | 'mistakes' = 'plan') {
  const deckId = currentDeck.value?.id ?? prefs.activeDeckId
  try {
    const items = await vocabApi.queue(deckId, mode)
    if (mode === 'mistakes' && items.length === 0) {
      showToast('当前暂无待强化错词')
      return
    }
    isMistakeMode.value = mode === 'mistakes'
    practiceQueue.value = items
    wordIdx.value = 0
    exampleIdx.value = 0
    resetWordTypingState()
    if (prefs.learnMode === 'listen' || prefs.autoSpeak) {
      void playWordPronunciation()
    }
  } catch (err) {
    showToast((err as Error).message)
  }
}

function resetWordTypingState() {
  charIdx.value = 0
  tempWrongChar.value = null
  wordHadError.value = false
  wordHadPeek.value = false
  showExampleInListen.value = false
  showChoices.value = false
  showAudioText.value = false
  showSentenceAnalysis.value = false
  showVocabNotes.value = false
  void loadCurrentImage()
}

async function loadCurrentImage() {
  const w = currentWord.value
  const imgFile = w?.meta?.imageFile
  if (!w || !imgFile) {
    currentImageSrc.value = null
    return
  }
  try {
    currentImageSrc.value = await vocabApi.wordImage(w.deckId, imgFile)
  } catch {
    currentImageSrc.value = null
  }
}

async function rateSentence(grade: 'good' | 'fuzzy' | 'hard') {
  const w = currentWord.value
  if (!w || locked.value) return
  locked.value = true
  const hadErr = grade === 'hard'
  const peeked = grade === 'fuzzy'
  if (hadErr) playErrorSound(prefs.errSoundProfile)
  else playCompleteSound(prefs.keySoundProfile)
  void vocabApi.record(w.id, hadErr, peeked).then(snap => applySnapshot(snap)).catch(() => {})
  setTimeout(() => {
    locked.value = false
    if (wordIdx.value + 1 < practiceQueue.value.length) {
      stepWord(1, true)
    } else {
      void loadQueue(isMistakeMode.value ? 'mistakes' : 'plan')
    }
  }, 160)
}

async function playWordPronunciation() {
  const w = currentWord.value
  if (!w) return
  if (w.audioFile) {
    try {
      const b64 = await vocabApi.wordAudio(w.deckId, w.audioFile)
      if (b64) {
        const ok = await playBase64Mp3(`${w.deckId}/${w.audioFile}`, b64)
        if (ok) return
      }
    } catch {
      // 回退到系统语音
    }
  }
  speakTts(w.word, prefs.accentLang, 0.95)
}

function playExamplePronunciation() {
  const ex = currentExample.value
  if (ex?.en) speakTts(ex.en, prefs.accentLang, 0.98)
}

function stepWord(delta: number, autoSpeak = true) {
  if (!practiceQueue.value.length) return
  resetWordTypingState()
  exampleIdx.value = 0
  wordIdx.value = (wordIdx.value + delta + practiceQueue.value.length) % practiceQueue.value.length
  if (autoSpeak && (prefs.learnMode === 'listen' || prefs.autoSpeak)) {
    void playWordPronunciation()
  }
}

function stepExample(delta: number) {
  const list = currentWord.value?.examples ?? []
  if (!list.length) return
  exampleIdx.value = (exampleIdx.value + delta + list.length) % list.length
}

function triggerStageAnim(cls: 'vt-shake' | 'vt-pop') {
  stageAnim.value = ''
  void nextTick(() => {
    stageAnim.value = cls
  })
}

async function handleTypedChar(ch: string) {
  if (locked.value || activeView.value !== 'learn' || planModal.open || importModal.open) return
  const item = currentWord.value
  if (!item) return

  if (!sessionStart) sessionStart = Date.now()
  totalKeys.value++

  const res = advanceTypingCursor(item.word, charIdx.value, ch, prefs.requireSpaceKey)
  if (res.matched) {
    rightKeys.value++
    charIdx.value = res.nextCursor
    playKeySound(prefs.keySoundProfile)

    if (res.completed) {
      combo.value++
      playCompleteSound(prefs.keySoundProfile)
      triggerStageAnim('vt-pop')
      locked.value = true

      const hadErr = wordHadError.value
      const hadPeek = wordHadPeek.value
      void vocabApi.record(item.id, hadErr, hadPeek).then(snap => applySnapshot(snap)).catch(() => {})

      setTimeout(() => {
        locked.value = false
        if (wordIdx.value + 1 < practiceQueue.value.length) {
          stepWord(1, true)
        } else {
          void loadQueue(isMistakeMode.value ? 'mistakes' : 'plan')
        }
      }, 240)
    }
  } else {
    combo.value = 0
    wordHadError.value = true
    tempWrongChar.value = ch
    playErrorSound(prefs.errSoundProfile)
    triggerStageAnim('vt-shake')
    locked.value = true

    // 首次敲错立即写入错词本
    void vocabApi.record(item.id, true, wordHadPeek.value).then(snap => applySnapshot(snap)).catch(() => {})

    setTimeout(() => {
      tempWrongChar.value = null
      if (prefs.penaltyMode === 'reset') {
        charIdx.value = 0
      }
      locked.value = false
    }, 300)
  }
}

function onGlobalKeyDown(e: KeyboardEvent) {
  if (e.isComposing) return

  // 优先拦截 Esc：若弹窗打开则关弹窗，若当前词已打了一半则重置本词，否则放行给宿主退回启动器
  if (e.key === 'Escape') {
    if (planModal.open) {
      e.preventDefault()
      e.stopImmediatePropagation()
      planModal.open = false
      return
    }
    if (importModal.open && !importModal.busy) {
      e.preventDefault()
      e.stopImmediatePropagation()
      importModal.open = false
      return
    }
    if (isWordFullscreen.value) {
      e.preventDefault()
      e.stopImmediatePropagation()
      isWordFullscreen.value = false
      return
    }
    if (activeView.value === 'learn' && charIdx.value > 0) {
      e.preventDefault()
      e.stopImmediatePropagation()
      charIdx.value = 0
      tempWrongChar.value = null
      return
    }
    return
  }

  if (e.key === 'Tab' && activeView.value === 'learn' && !planModal.open && !importModal.open) {
    e.preventDefault()
    peeking.value = true
    wordHadPeek.value = true
    return
  }

  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'j') {
    e.preventDefault()
    void playWordPronunciation()
    return
  }

  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'l') {
    e.preventDefault()
    playExamplePronunciation()
    return
  }

  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'e') {
    e.preventDefault()
    if (activeView.value === 'learn') {
      if (isSentenceDeck.value) {
        showSentenceAnalysis.value = !showSentenceAnalysis.value
      } else if (isClozeDeck.value && currentWord.value?.meta?.audioText) {
        showAudioText.value = !showAudioText.value
      } else {
        const hasListenExample = prefs.learnMode === 'listen' && Boolean(currentExample.value)
        const hasNotes = Boolean(currentWord.value?.meta?.sections?.length)
        if (hasListenExample && hasNotes) {
          const next = !(showExampleInListen.value || showVocabNotes.value)
          showExampleInListen.value = next
          showVocabNotes.value = next
        } else if (hasListenExample) {
          showExampleInListen.value = !showExampleInListen.value
        } else if (hasNotes) {
          showVocabNotes.value = !showVocabNotes.value
        }
      }
    }
    return
  }

  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'h') {
    e.preventDefault()
    if (activeView.value === 'learn' && isClozeDeck.value && currentWord.value?.meta?.choices?.length) {
      showChoices.value = !showChoices.value
    }
    return
  }

  const activeEl = document.activeElement
  const tag = activeEl?.tagName
  if ((tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA') && activeEl !== hiddenTyper.value) {
    return
  }

  if (e.ctrlKey || e.metaKey || e.altKey) return
  if (activeView.value !== 'learn' || planModal.open || importModal.open) return

  if (e.key === 'ArrowLeft') {
    e.preventDefault()
    stepWord(-1)
    return
  }
  if (e.key === 'ArrowRight') {
    e.preventDefault()
    stepWord(1)
    return
  }
  if (e.key === 'ArrowUp') {
    e.preventDefault()
    stepExample(-1)
    return
  }
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    stepExample(1)
    return
  }

  // 长难句精读模式：Space 展开/收起解析，1/2/3 直接 SRS 评级
  if (isSentenceDeck.value) {
    if (e.key === ' ') {
      e.preventDefault()
      showSentenceAnalysis.value = !showSentenceAnalysis.value
      return
    }
    if (e.key === '1') {
      e.preventDefault()
      void rateSentence('good')
      return
    }
    if (e.key === '2') {
      e.preventDefault()
      void rateSentence('fuzzy')
      return
    }
    if (e.key === '3') {
      e.preventDefault()
      void rateSentence('hard')
      return
    }
    return
  }

  if (e.key.length === 1 && /^[a-zA-Z \-']$/.test(e.key)) {
    e.preventDefault()
    void handleTypedChar(e.key)
  }
}

function onGlobalKeyUp(e: KeyboardEvent) {
  if (e.key === 'Tab') {
    peeking.value = false
  }
}

function onHiddenInput() {
  const el = hiddenTyper.value
  if (!el || !el.value) return
  const ch = el.value[el.value.length - 1]
  el.value = ''
  if (/^[a-zA-Z \-']$/.test(ch)) {
    void handleTypedChar(ch)
  }
}

function focusTyper() {
  hiddenTyper.value?.focus({ preventScroll: true })
}

// 交互切换函数
function toggleTheme() {
  prefs.isLightMode = !prefs.isLightMode
  prefs.glassAlpha = prefs.isLightMode ? 46 : 68
  void persistSettings()
}

function setLearnMode(mode: 'look' | 'listen') {
  prefs.learnMode = mode
  charIdx.value = 0
  showExampleInListen.value = false
  void persistSettings()
  if (mode === 'listen') void playWordPronunciation()
}

function toggleSidebar() {
  prefs.sidebarCollapsed = !prefs.sidebarCollapsed
  void persistSettings()
}

function toggleWordFullscreen() {
  isWordFullscreen.value = !isWordFullscreen.value
  if (isWordFullscreen.value) {
    activeView.value = 'learn'
    void nextTick(() => focusTyper())
  }
}

function cycleWordColorStyle() {
  const order: Array<'colorful' | 'gradient' | 'classic'> = ['colorful', 'gradient', 'classic']
  prefs.wordColorStyle = order[(order.indexOf(prefs.wordColorStyle) + 1) % order.length]
  void persistSettings()
}

function quickCycleKeySound() {
  const idx = KEY_SOUND_OPTIONS.findIndex(o => o.id === prefs.keySoundProfile)
  const next = KEY_SOUND_OPTIONS[(idx + 1) % KEY_SOUND_OPTIONS.length]
  prefs.keySoundProfile = next.id
  playKeySound(prefs.keySoundProfile)
  void persistSettings()
}

async function selectDeck(deckId: string, goLearn = false) {
  prefs.activeDeckId = deckId
  void persistSettings()
  await loadQueue('plan')
  if (goLearn) activeView.value = 'learn'
}

// 每日学习方案配置
function openPlanDialog(d: DeckSummary) {
  planModal.deckId = d.id
  planModal.deckName = d.name
  planModal.totalWords = d.totalWords
  planModal.learnedWords = d.learnedWords
  planModal.dailyGoal = d.dailyGoal
  planModal.order = d.order
  planModal.open = true
}

async function savePlanDialog() {
  try {
    const snap = await vocabApi.updatePlan(planModal.deckId, planModal.dailyGoal, planModal.order)
    applySnapshot(snap)
    planModal.open = false
    if (planModal.deckId === prefs.activeDeckId) {
      await loadQueue('plan')
    }
    showToast('每日学习方案已保存')
  } catch (err) {
    showToast((err as Error).message)
  }
}

async function removeDeck(d: DeckSummary) {
  try {
    const snap = await vocabApi.deleteDeck(d.id)
    applySnapshot(snap)
    await loadQueue('plan')
    showToast(`已移除词库「${d.name}」`)
  } catch (err) {
    showToast((err as Error).message)
  }
}

// 上传与解析 .apkg 组卡包
async function startUploadApkg() {
  try {
    const info = await vocabApi.pickApkg()
    if (!info) return
    importModal.inspection = info
    importModal.deckName = info.suggestedDeckName
    importModal.deckType = info.deckType ?? 'vocab'
    importModal.dailyGoal = info.deckType === 'sentence' ? 10 : info.deckType === 'cloze' ? 20 : 35
    importModal.order = 'seq'
    importModal.mapping = {
      rubric: null,
      choices: null,
      unit: null,
      category: null,
      image: null,
      audioText: null,
      ...info.suggestedMapping,
    }
    importModal.open = true
  } catch (err) {
    showToast((err as Error).message)
  }
}

async function confirmImportApkg() {
  if (!importModal.inspection || importModal.busy) return
  importModal.busy = true
  try {
    const snap = await vocabApi.importApkg({
      path: importModal.inspection.path,
      deckName: importModal.deckName,
      deckType: importModal.deckType,
      dailyGoal: Number(importModal.dailyGoal) || 30,
      order: importModal.order,
      mapping: { ...importModal.mapping },
    })
    applySnapshot(snap)
    importModal.open = false
    if (snap.importedDeckId) {
      await selectDeck(snap.importedDeckId, false)
    }
    showToast(`成功导入 ${snap.importedCount ?? 0} 个词条并生成学习计划`)
  } catch (err) {
    showToast((err as Error).message)
  } finally {
    importModal.busy = false
  }
}

// 动态数据存储路径
async function browseStorageDirectory() {
  try {
    const picked = await vocabApi.pickStorageDir()
    if (picked) storagePathInput.value = picked
  } catch (err) {
    showToast((err as Error).message)
  }
}

async function applyStorageDirectory() {
  try {
    const snap = await vocabApi.setStorageDir(storagePathInput.value, migrateOnRelocate.value)
    applySnapshot(snap)
    await loadQueue('plan')
    showToast(migrateOnRelocate.value ? '存储路径已更新并完成数据迁移' : '已切换至新数据存储路径')
  } catch (err) {
    showToast((err as Error).message)
  }
}

async function clearMistakeRecords() {
  try {
    const snap = await vocabApi.clearMistakes()
    applySnapshot(snap)
    if (isMistakeMode.value) await loadQueue('plan')
  } catch (err) {
    showToast((err as Error).message)
  }
}

async function startMistakeDrill() {
  await loadQueue('mistakes')
  if (isMistakeMode.value) activeView.value = 'learn'
}

// ==================== 雨窗天际散景与水滴折射底层画布 ====================
function drawRainyWindowBackdrop() {
  const canvas = rainCanvas.value
  if (!canvas) return
  const dpr = Math.min(window.devicePixelRatio || 1, 2)
  const w = window.innerWidth
  const h = window.innerHeight
  canvas.width = Math.floor(w * dpr)
  canvas.height = Math.floor(h * dpr)
  const ctx = canvas.getContext('2d')
  if (!ctx) return
  ctx.scale(dpr, dpr)

  const skyGrad = ctx.createLinearGradient(0, 0, w * 0.25, h)
  skyGrad.addColorStop(0.0, '#b8d2e6')
  skyGrad.addColorStop(0.28, '#7e9fb8')
  skyGrad.addColorStop(0.50, '#5c5957')
  skyGrad.addColorStop(0.74, '#3b5669')
  skyGrad.addColorStop(1.0, '#c89668')
  ctx.fillStyle = skyGrad
  ctx.fillRect(0, 0, w, h)

  const bokehs = [
    { x: w * 0.16, y: h * 0.92, r: Math.max(w, h) * 0.42, c0: 'rgba(238, 174, 118, 0.72)', c1: 'rgba(238, 174, 118, 0)' },
    { x: w * 0.46, y: h * 0.12, r: Math.max(w, h) * 0.44, c0: 'rgba(222, 238, 250, 0.65)', c1: 'rgba(222, 238, 250, 0)' },
    { x: w * 0.86, y: h * 0.76, r: Math.max(w, h) * 0.48, c0: 'rgba(24, 54, 74, 0.78)', c1: 'rgba(24, 54, 74, 0)' },
    { x: w * 0.72, y: h * 0.42, r: Math.max(w, h) * 0.32, c0: 'rgba(138, 108, 86, 0.48)', c1: 'rgba(138, 108, 86, 0)' },
  ]
  for (const b of bokehs) {
    const g = ctx.createRadialGradient(b.x, b.y, 0, b.x, b.y, b.r)
    g.addColorStop(0, b.c0)
    g.addColorStop(1, b.c1)
    ctx.fillStyle = g
    ctx.fillRect(0, 0, w, h)
  }

  let seed = 20261229
  const rand = () => {
    seed = (seed * 1664525 + 1013904223) % 4294967296
    return seed / 4294967296
  }

  ctx.save()
  ctx.rotate(0.08)
  for (let i = 0; i < 42; i++) {
    const sx = rand() * w * 1.15 - w * 0.05
    const sy = rand() * h * 0.3
    const len = h * (0.4 + rand() * 0.7)
    const sw = 3 + rand() * 9
    const streakGrad = ctx.createLinearGradient(sx, sy, sx + sw, sy)
    streakGrad.addColorStop(0, 'rgba(15, 35, 50, 0.08)')
    streakGrad.addColorStop(0.5, 'rgba(255, 255, 255, 0.10)')
    streakGrad.addColorStop(1, 'rgba(15, 35, 50, 0.05)')
    ctx.fillStyle = streakGrad
    ctx.beginPath()
    ctx.roundRect(sx, sy, sw, len, sw / 2)
    ctx.fill()
  }

  const dropCount = Math.min(420, Math.floor((w * h) / 2600))
  for (let i = 0; i < dropCount; i++) {
    const dx = rand() * w * 1.1 - w * 0.04
    const dy = rand() * h * 1.05 - h * 0.02
    const isLarge = rand() > 0.72
    const rx = isLarge ? 2.6 + rand() * 5.2 : 1.0 + rand() * 2.1
    const ry = rx * (isLarge ? 1.25 + rand() * 0.85 : 1.05 + rand() * 0.3)

    ctx.fillStyle = 'rgba(8, 22, 34, 0.28)'
    ctx.beginPath()
    ctx.ellipse(dx + 0.8, dy + 1.1, rx, ry, 0, 0, Math.PI * 2)
    ctx.fill()

    const dGrad = ctx.createLinearGradient(dx - rx, dy - ry, dx + rx, dy + ry)
    dGrad.addColorStop(0, 'rgba(14, 38, 54, 0.42)')
    dGrad.addColorStop(0.55, 'rgba(160, 200, 222, 0.18)')
    dGrad.addColorStop(1, dy > h * 0.6 ? 'rgba(255, 220, 185, 0.62)' : 'rgba(235, 248, 255, 0.65)')
    ctx.fillStyle = dGrad
    ctx.beginPath()
    ctx.ellipse(dx, dy, rx, ry, 0, 0, Math.PI * 2)
    ctx.fill()

    if (rx > 1.8) {
      ctx.fillStyle = 'rgba(255, 255, 255, 0.72)'
      ctx.beginPath()
      ctx.ellipse(dx - rx * 0.32, dy - ry * 0.34, rx * 0.24, ry * 0.2, -0.4, 0, Math.PI * 2)
      ctx.fill()
    }
  }
  ctx.restore()
}

onMounted(async () => {
  drawRainyWindowBackdrop()
  window.addEventListener('resize', drawRainyWindowBackdrop)
  window.addEventListener('keydown', onGlobalKeyDown, true)
  window.addEventListener('keyup', onGlobalKeyUp, true)

  try {
    const snap = await vocabApi.snapshot()
    applySnapshot(snap, true)
    await loadQueue('plan')
  } catch (err) {
    showToast((err as Error).message)
  }
})

onUnmounted(() => {
  window.removeEventListener('resize', drawRainyWindowBackdrop)
  window.removeEventListener('keydown', onGlobalKeyDown, true)
  window.removeEventListener('keyup', onGlobalKeyUp, true)
})
</script>

<template>
  <div
    class="vt-root"
    :class="{
      'light-mode': prefs.isLightMode,
      'fullscreen-word': isWordFullscreen,
      'sidebar-hidden': prefs.sidebarCollapsed || isWordFullscreen,
    }"
    :style="rootStyleVars"
  >
    <canvas ref="rainCanvas" class="vt-rain-canvas"></canvas>
    <input
      ref="hiddenTyper"
      type="text"
      autocomplete="off"
      autocapitalize="off"
      autocorrect="off"
      spellcheck="false"
      class="vt-sr-only"
      aria-label="单词拼写输入"
      @input="onHiddenInput"
    />

    <!-- ======================= 左侧半透明烟熏玻璃菜单栏 ======================= -->
    <aside v-show="!prefs.sidebarCollapsed && !isWordFullscreen" class="vt-sidebar">
      <div>
        <div class="vt-brand-row">
          <div class="vt-brand">
            <div class="vt-logo">词</div>
            <span class="vt-brand-title">词刻</span>
          </div>

          <div style="display: flex; align-items: center; gap: 6px;">
            <button type="button" class="vt-glass-pill vt-theme-btn" @click="toggleTheme">
              <span>{{ prefs.isLightMode ? '🌙' : '☀️' }}</span>
            </button>
            <button
              type="button"
              class="vt-glass-pill vt-theme-btn"
              title="隐藏侧边栏"
              @click="toggleSidebar"
            >
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="9" y1="3" x2="9" y2="21"/><path d="m15 15-3-3 3-3"/></svg>
            </button>
          </div>
        </div>

        <nav class="vt-nav">
          <button
            type="button"
            class="vt-nav-item"
            :class="{ active: activeView === 'learn' }"
            @click="activeView = 'learn'"
          >
            <span class="vt-nav-label">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="2" y="4" width="20" height="16" rx="2"/><path d="M6 8h.01M10 8h.01M14 8h.01M18 8h.01M8 12h.01M12 12h.01M16 12h.01M7 16h10"/></svg>
              <span>跟打学习</span>
            </span>
          </button>

          <button
            type="button"
            class="vt-nav-item"
            :class="{ active: activeView === 'decks' }"
            @click="activeView = 'decks'"
          >
            <span class="vt-nav-label">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/></svg>
              <span>组卡词库</span>
            </span>
            <span class="vt-glass-pill vt-count-badge">{{ decks.length }}</span>
          </button>

          <button
            type="button"
            class="vt-nav-item"
            :class="{ active: activeView === 'mistakes' }"
            @click="activeView = 'mistakes'"
          >
            <span class="vt-nav-label">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>
              <span>错词与进度</span>
            </span>
            <span v-if="mistakes.length > 0" class="vt-count-badge danger">{{ mistakes.length }}</span>
          </button>

          <button
            type="button"
            class="vt-nav-item"
            :class="{ active: activeView === 'settings' }"
            @click="activeView = 'settings'"
          >
            <span class="vt-nav-label">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z"/></svg>
              <span>系统设置</span>
            </span>
          </button>
        </nav>
      </div>

      <!-- 左下角当前每日计划摘要 -->
      <div v-if="currentDeck" class="vt-glass-pill vt-plan-mini">
        <div class="vt-plan-mini-row">
          <span style="font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 118px;">
            {{ currentDeck.name }}
          </span>
          <span class="vt-mono" style="font-weight: 700; color: var(--vt-accent);">
            {{ currentDeck.todayLearned }} / {{ currentDeck.dailyGoal }}
          </span>
        </div>
        <div class="vt-progress-track">
          <div
            class="vt-progress-fill"
            :style="{ width: `${Math.min(100, Math.round((currentDeck.todayLearned / Math.max(1, currentDeck.dailyGoal)) * 100))}%` }"
          ></div>
        </div>
        <div class="vt-plan-mini-row" style="color: var(--vt-muted);">
          <span>今日计划</span>
          <span>约 {{ calcRemainingDays(currentDeck.totalWords, currentDeck.learnedWords, currentDeck.dailyGoal) }} 天学完</span>
        </div>
      </div>
    </aside>

    <!-- ======================= 右侧主内容区 ======================= -->
    <div class="vt-main">
      <!-- ************ 菜单 1：跟打学习 ************ -->
      <main v-if="activeView === 'learn'" class="vt-container" :class="{ fullscreen: isWordFullscreen }">
        <header v-show="!isWordFullscreen" class="vt-learn-topbar">
          <div class="vt-topbar-left">
            <button
              v-if="prefs.sidebarCollapsed"
              type="button"
              class="vt-btn vt-icon-only"
              title="显示侧边栏"
              @click="toggleSidebar"
            >
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="9" y1="3" x2="9" y2="21"/><path d="m14 9 3 3-3 3"/></svg>
            </button>

            <select
              class="vt-input"
              :value="currentDeck?.id"
              @change="selectDeck(($event.target as HTMLSelectElement).value, false)"
            >
              <option v-for="d in decks" :key="d.id" :value="d.id">{{ d.name }}</option>
            </select>

            <button type="button" class="vt-btn" @click="quickCycleKeySound">
              ⌨️ <span>{{ keySoundShortLabel }}</span>
            </button>

            <span v-if="isMistakeMode" class="vt-count-badge danger" style="padding: 4px 10px; font-weight: 600;">
              错词重练
            </span>
          </div>

          <div v-if="!isSentenceDeck" class="vt-segmented">
            <button type="button" :class="{ active: prefs.learnMode === 'look' }" @click="setLearnMode('look')">
              {{ isClozeDeck ? '看题填空' : '看词跟打' }}
            </button>
            <button type="button" :class="{ active: prefs.learnMode === 'listen' }" @click="setLearnMode('listen')">
              {{ isClozeDeck ? '听写填空' : '听音拼写' }}
            </button>
          </div>
          <span v-else class="vt-glass-pill" style="padding: 6px 14px; font-size: 13px; font-weight: 600; color: var(--vt-accent);">
            长难句精读
          </span>

          <div class="vt-glass-pill vt-metrics vt-mono">
            <span>WPM <strong>{{ wpm }}</strong></span>
            <span>准确率 <strong style="color: var(--vt-emerald);">{{ accuracy }}%</strong></span>
            <span>连击 <strong style="color: var(--vt-accent);">{{ combo }}</strong></span>
          </div>
        </header>

        <section v-if="currentWord" class="vt-glass-card vt-stage-card" @click="focusTyper">
          <div class="vt-top-line">
            <div
              class="vt-top-line-fill"
              :style="{ width: `${Math.round(((wordIdx + 1) / Math.max(1, practiceQueue.length)) * 100)}%` }"
            ></div>
          </div>

          <div class="vt-stage-tools" @click.stop>
            <button type="button" class="vt-glass-pill vt-icon-pill" @click="cycleWordColorStyle">
              🎨 <span style="margin-left: 4px;">{{ colorStyleLabel }}</span>
            </button>
            <button type="button" class="vt-glass-pill vt-icon-pill" title="上一词 (←)" @click="stepWord(-1)">←</button>
            <button type="button" class="vt-glass-pill vt-icon-pill" title="下一词 (→)" @click="stepWord(1)">→</button>
            <button
              type="button"
              class="vt-glass-pill vt-icon-pill"
              :title="isWordFullscreen ? '退出全屏 (Esc)' : '全屏显示学习区'"
              @click="toggleWordFullscreen"
            >
              <svg v-if="!isWordFullscreen" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M8 3H5a2 2 0 0 0-2 2v3m18 0V5a2 2 0 0 0-2-2h-3m0 18h3a2 2 0 0 0 2-2v-3M3 16v3a2 2 0 0 0 2 2h3"/></svg>
              <svg v-else width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M8 3v3a2 2 0 0 1-2 2H3m18 0h-3a2 2 0 0 1-2-2V3m0 18v-3a2 2 0 0 1 2-2h3M3 16h3a2 2 0 0 1 2 2v3"/></svg>
              <span style="margin-left: 4px;">{{ isWordFullscreen ? '退出全屏' : '全屏' }}</span>
            </button>
          </div>

          <!-- ========== 场景 B：语法完形填空卡 (English Grammar In Use Exercises) ========== -->
          <template v-if="isClozeDeck && currentWord.meta">
            <div v-if="currentWord.meta.category || currentWord.meta.unit" class="vt-meta-badges">
              <span v-if="currentWord.meta.category" class="vt-glass-pill vt-meta-chip">{{ currentWord.meta.category }}</span>
              <span v-if="currentWord.meta.unit" class="vt-glass-pill vt-meta-chip accent">{{ currentWord.meta.unit }}</span>
            </div>

            <div v-if="currentWord.meta.rubric" class="vt-cloze-rubric">
              {{ currentWord.meta.rubric }}
            </div>

            <img v-if="currentImageSrc" :src="currentImageSrc" alt="Exercise illustration" class="vt-cloze-image" />

            <!-- 句子 + 内嵌逐字母填空槽位 -->
            <div class="vt-cloze-sentence" :class="stageAnim">
              <span v-if="currentWord.meta.prefix" class="vt-cloze-part">{{ currentWord.meta.prefix }}</span>
              <span class="vt-cloze-blank vt-mono" :class="prefs.wordColorStyle">
                <span
                  v-for="(ch, idx) in currentWord.word.split('')"
                  :key="`${currentWord.id}-${idx}`"
                  class="vt-char"
                  :class="{
                    done: idx < charIdx,
                    err: idx === charIdx && tempWrongChar !== null,
                    active: idx === charIdx && tempWrongChar === null,
                    'pending-char': idx > charIdx,
                    'vowel-pending': idx > charIdx && 'aeiouAEIOU'.includes(ch),
                    'dictation-slot':
                      ch !== ' ' &&
                      !peeking &&
                      idx >= charIdx &&
                      !(idx === charIdx && tempWrongChar !== null),
                  }"
                >
                  <template v-if="idx === charIdx && tempWrongChar !== null">
                    <span v-if="tempWrongChar === ' '" class="vt-space-glyph"></span>
                    <template v-else>{{ tempWrongChar }}</template>
                  </template>
                  <template v-else-if="ch === ' '">
                    <span class="vt-space-glyph"></span>
                  </template>
                  <template v-else-if="!peeking && idx >= charIdx">_</template>
                  <template v-else>{{ ch }}</template>
                </span>
              </span>
              <span v-if="currentWord.meta.suffix" class="vt-cloze-part">{{ currentWord.meta.suffix }}</span>
            </div>

            <!-- 发音与提示操作栏 -->
            <div class="vt-cloze-actions" @click.stop>
              <button
                v-if="currentWord.audioFile || currentWord.meta.prefix || currentWord.meta.suffix"
                type="button"
                class="vt-glass-pill vt-audio-btn"
                @click="playWordPronunciation"
              >
                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
                  <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/>
                  <path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>
                </svg>
                <span>{{ currentWord.audioFile ? '播放听力' : '朗读答案' }}</span>
                <span class="vt-kbd vt-mono">Ctrl+J</span>
              </button>

              <button
                v-if="currentWord.meta.choices.length > 0"
                type="button"
                class="vt-glass-pill vt-mini-btn"
                @click="showChoices = !showChoices"
              >
                <span>{{ showChoices ? '隐藏候选词' : '提示候选词' }}</span>
                <span class="vt-kbd vt-mono">Ctrl+H</span>
              </button>

              <button
                v-if="currentWord.meta.audioText"
                type="button"
                class="vt-glass-pill vt-mini-btn"
                @click="showAudioText = !showAudioText"
              >
                <span>{{ showAudioText ? '隐藏原文' : '听力原文' }}</span>
                <span class="vt-kbd vt-mono">Ctrl+E</span>
              </button>

              <span class="vt-phonetic-text" style="font-size: 12.5px;">按住 Tab 查看答案</span>
            </div>

            <!-- 候选词胶囊列表 -->
            <div v-if="showChoices && currentWord.meta.choices.length > 0" class="vt-choice-list" @click.stop>
              <span v-for="(c, cIdx) in currentWord.meta.choices" :key="cIdx" class="vt-glass-pill vt-choice-chip">
                {{ c }}
              </span>
            </div>

            <!-- 听力原文 -->
            <div v-if="showAudioText && currentWord.meta.audioText" class="vt-glass-pill vt-example-card" @click.stop>
              <div class="vt-example-head">
                <span style="font-weight: 600; color: var(--vt-accent);">听力原文</span>
              </div>
              <div class="vt-example-en">{{ currentWord.meta.audioText }}</div>
            </div>
          </template>

          <!-- ========== 场景 C：长难句精读与结构分析卡 (通用多字段富文本) ========== -->
          <template v-else-if="isSentenceDeck">
            <div v-if="sentenceBadges.length" class="vt-meta-badges">
              <span
                v-for="(badge, bIdx) in sentenceBadges"
                :key="bIdx"
                class="vt-glass-pill vt-meta-chip"
                :class="{ accent: bIdx > 0 }"
              >
                {{ badge }}
              </span>
            </div>

            <div class="vt-sentence-text">{{ currentWord.word }}</div>

            <div v-if="currentWord.meta?.tip" class="vt-sentence-tip">
              💡 {{ currentWord.meta.tip }}
            </div>

            <img v-if="currentImageSrc" :src="currentImageSrc" alt="Sentence note image" class="vt-cloze-image" />

            <div class="vt-cloze-actions" @click.stop>
              <button type="button" class="vt-glass-pill vt-audio-btn" @click="playWordPronunciation">
                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
                  <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/>
                  <path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>
                </svg>
                <span>朗读长句</span>
                <span class="vt-kbd vt-mono">Ctrl+J</span>
              </button>

              <button
                type="button"
                class="vt-glass-pill vt-mini-btn"
                @click="showSentenceAnalysis = !showSentenceAnalysis"
              >
                <span>{{ showSentenceAnalysis ? '收起解析' : '显示译文与解析' }}</span>
                <span class="vt-kbd vt-mono">Space</span>
              </button>
            </div>

            <div
              v-if="showSentenceAnalysis && (currentWord.meta?.sections?.length || currentWord.meta?.analysis)"
              class="vt-glass-pill vt-analysis-card"
              @click.stop
            >
              <div v-if="currentWord.meta?.sections?.length" class="vt-analysis-sections">
                <section
                  v-for="(sec, sIdx) in currentWord.meta.sections"
                  :key="sIdx"
                  class="vt-analysis-section"
                >
                  <div v-if="sec.label" class="vt-analysis-label">{{ sec.label }}</div>
                  <!-- 内容已由 Rust 端 sanitize_rich_html 净化，仅保留安全语义标签与 class -->
                  <div class="vt-analysis-body" v-html="sec.html"></div>
                </section>
              </div>
              <div v-else class="vt-analysis-plain">{{ currentWord.meta?.analysis }}</div>
            </div>

            <div class="vt-srs-actions" @click.stop>
              <button type="button" class="vt-btn vt-btn-primary" @click="rateSentence('good')">
                <span>掌握</span>
                <span class="vt-kbd vt-mono">1</span>
              </button>
              <button type="button" class="vt-btn" @click="rateSentence('fuzzy')">
                <span>模糊</span>
                <span class="vt-kbd vt-mono">2</span>
              </button>
              <button type="button" class="vt-btn vt-btn-danger" @click="rateSentence('hard')">
                <span>不懂（记入错题）</span>
                <span class="vt-kbd vt-mono">3</span>
              </button>
            </div>
          </template>

          <!-- ========== 场景 A：经典单词/短语跟打与听音拼写 ========== -->
          <template v-else>
          <!-- 绝对视觉中心：超大号多彩单词/短语 -->
          <div
            class="vt-word-stage vt-mono"
            :class="[prefs.wordColorStyle, stageAnim]"
          >
            <span
              v-for="(ch, idx) in currentWord.word.split('')"
              :key="`${currentWord.id}-${idx}`"
              class="vt-char"
              :class="{
                done: idx < charIdx,
                err: idx === charIdx && tempWrongChar !== null,
                active: idx === charIdx && tempWrongChar === null,
                'pending-char': idx > charIdx,
                'vowel-pending': idx > charIdx && 'aeiouAEIOU'.includes(ch),
                'dictation-slot':
                  ch !== ' ' &&
                  prefs.learnMode === 'listen' &&
                  !peeking &&
                  idx >= charIdx &&
                  !(idx === charIdx && tempWrongChar !== null),
              }"
            >
              <template v-if="idx === charIdx && tempWrongChar !== null">
                <span v-if="tempWrongChar === ' '" class="vt-space-glyph"></span>
                <template v-else>{{ tempWrongChar }}</template>
              </template>
              <template v-else-if="ch === ' '">
                <span class="vt-space-glyph"></span>
              </template>
              <template v-else-if="prefs.learnMode === 'listen' && !peeking && idx >= charIdx">_</template>
              <template v-else>{{ ch }}</template>
            </span>
          </div>

          <!-- 音标与单词发音 -->
          <div class="vt-phonetic-row" @click.stop>
            <span class="vt-phonetic-text vt-mono">
              {{ prefs.learnMode === 'listen' && !peeking ? '按住 Tab 查看拼写' : (currentWord.phonetic || `/${currentWord.word}/`) }}
            </span>
            <button type="button" class="vt-glass-pill vt-audio-btn" @click="playWordPronunciation">
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
                <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/>
                <path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>
              </svg>
              <span class="vt-kbd vt-mono">Ctrl+J</span>
            </button>
          </div>

          <!-- 彩色词性胶囊 + 核心释义 -->
          <div class="vt-meaning-row">
            <span v-for="(d, dIdx) in currentWord.defs" :key="dIdx" style="display: inline-flex; align-items: center;">
              <span class="pos-badge" :class="d.cls">{{ d.pos }}</span>
              <span>{{ d.text }}</span>
            </span>
          </div>

          <!-- 多条双语例句玻璃卡（听音拼写时默认隐藏，可点击或按 Ctrl+E 切换显示；支持 ↑/↓ 切换与 Ctrl+L 朗读） -->
          <template v-if="currentExample">
            <button
              v-if="!isExampleVisible"
              type="button"
              class="vt-glass-pill vt-example-reveal-btn"
              @click.stop="showExampleInListen = true"
            >
              <span>显示例句</span>
              <span class="vt-kbd vt-mono">Ctrl+E</span>
            </button>
            <div v-else class="vt-glass-pill vt-example-card" @click.stop>
              <div class="vt-example-head">
                <div style="display: flex; align-items: center; gap: 8px;">
                  <span style="font-weight: 600; color: var(--vt-accent);">例句</span>
                  <span class="vt-mono">{{ (exampleIdx % currentWord.examples.length) + 1 }} / {{ currentWord.examples.length }}</span>
                </div>
                <div class="vt-example-actions">
                  <button
                    v-if="prefs.learnMode === 'listen'"
                    type="button"
                    class="vt-mini-btn"
                    title="隐藏例句 (Ctrl+E)"
                    @click="showExampleInListen = false"
                  >
                    <span>隐藏</span>
                    <span class="vt-kbd vt-mono">Ctrl+E</span>
                  </button>
                  <button type="button" class="vt-mini-btn" title="上一条例句 (↑)" @click="stepExample(-1)">↑</button>
                  <button type="button" class="vt-mini-btn" title="下一条例句 (↓)" @click="stepExample(1)">↓</button>
                  <button type="button" class="vt-mini-btn" @click="playExamplePronunciation">
                    <span>🔊 读例句</span>
                    <span class="vt-kbd vt-mono">Ctrl+L</span>
                  </button>
                </div>
              </div>
              <div class="vt-example-en" v-html="highlightedExampleHtml"></div>
              <div v-if="currentExample.zh" class="vt-example-zh">{{ currentExample.zh }}</div>
            </div>
          </template>

          <!-- 拓展字段：助记 / 词源 / 考点笔记（兼容 GRE 红宝书等多字段单词卡） -->
          <template v-if="currentWord.meta?.sections?.length">
            <button
              type="button"
              class="vt-glass-pill vt-example-reveal-btn vt-notes-toggle"
              @click.stop="showVocabNotes = !showVocabNotes"
            >
              <span>{{ showVocabNotes ? '收起助记与词源' : `助记与词源 (${currentWord.meta.sections.length})` }}</span>
              <span class="vt-kbd vt-mono">Ctrl+E</span>
            </button>
            <div v-if="showVocabNotes" class="vt-glass-pill vt-analysis-card vt-vocab-notes-card" @click.stop>
              <div class="vt-analysis-sections">
                <section
                  v-for="(sec, sIdx) in currentWord.meta.sections"
                  :key="sIdx"
                  class="vt-analysis-section"
                >
                  <div v-if="sec.label" class="vt-analysis-label">{{ sec.label }}</div>
                  <div class="vt-analysis-body" v-html="sec.html"></div>
                </section>
              </div>
            </div>
          </template>
          </template>
        </section>
      </main>

      <!-- ************ 菜单 2：组卡词库与每日学习方案 ************ -->
      <section v-else-if="activeView === 'decks'" class="vt-container">
        <div class="vt-page-header">
          <div style="display: flex; align-items: center; gap: 10px;">
            <button
              v-if="prefs.sidebarCollapsed"
              type="button"
              class="vt-btn vt-icon-only"
              title="显示侧边栏"
              @click="toggleSidebar"
            >
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="9" y1="3" x2="9" y2="21"/><path d="m14 9 3 3-3 3"/></svg>
            </button>
            <h1 class="vt-page-title">组卡词库与学习方案</h1>
          </div>
          <button type="button" class="vt-btn vt-btn-primary" @click="startUploadApkg">
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="17 8 12 3 7 8"/><line x1="12" y1="3" x2="12" y2="15"/></svg>
            <span>上传组卡资源 (.apkg)</span>
          </button>
        </div>

        <div class="vt-stack">
          <div
            v-for="d in decks"
            :key="d.id"
            class="vt-glass-card vt-deck-card"
            :class="{ current: d.id === currentDeck?.id }"
          >
            <div class="vt-deck-top">
              <div>
                <div style="display: flex; align-items: center; gap: 10px;">
                  <h3 style="font-size: 16px; font-weight: 700;">{{ d.name }}</h3>
                  <span
                    class="vt-glass-pill"
                    style="font-size: 11.5px; padding: 2px 8px; color: var(--vt-muted);"
                  >
                    {{ deckTypeLabel(d.deckType) }}
                  </span>
                  <span
                    v-if="d.id === currentDeck?.id"
                    style="font-size: 12px; padding: 2px 10px; border-radius: 999px; font-weight: 600; background: var(--vt-accent-soft); color: var(--vt-accent);"
                  >
                    当前学习
                  </span>
                </div>
                <div class="vt-deck-meta">
                  <span>总词量 <strong style="color: var(--vt-fg);">{{ d.totalWords }}</strong></span>
                  <span>已学 <strong style="color: var(--vt-fg);">{{ d.learnedWords }}</strong></span>
                  <span>剩余 <strong style="color: var(--vt-fg);">{{ Math.max(0, d.totalWords - d.learnedWords) }}</strong></span>
                </div>
              </div>

              <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                <button type="button" class="vt-btn" @click="openPlanDialog(d)">每日学习方案</button>
                <button
                  v-if="decks.length > 1"
                  type="button"
                  class="vt-btn vt-btn-danger"
                  @click="removeDeck(d)"
                >
                  移除
                </button>
                <button
                  type="button"
                  class="vt-btn vt-btn-primary"
                  @click="selectDeck(d.id, true)"
                >
                  {{ d.id === currentDeck?.id ? '继续学习' : '开始学习' }}
                </button>
              </div>
            </div>

            <div style="display: flex; flex-direction: column; gap: 8px;">
              <div class="vt-progress-track" style="height: 8px;">
                <div
                  class="vt-progress-fill"
                  :style="{ width: `${Math.min(100, Math.round((d.learnedWords / Math.max(1, d.totalWords)) * 100))}%` }"
                ></div>
              </div>
              <div style="display: flex; flex-wrap: wrap; justify-content: space-between; font-size: 12.5px; color: var(--vt-muted);">
                <span>
                  每天学习 <strong class="vt-mono" style="color: var(--vt-accent);">{{ d.dailyGoal }} 词/天</strong>
                  · {{ d.order === 'seq' ? '顺序出词' : '随机乱序' }}
                </span>
                <span>
                  预计还需
                  <strong class="vt-mono" style="color: var(--vt-fg);">
                    {{ calcRemainingDays(d.totalWords, d.learnedWords, d.dailyGoal) }} 天
                  </strong>
                  学完（{{ formatFinishDate(calcRemainingDays(d.totalWords, d.learnedWords, d.dailyGoal)) }} 完成）
                </span>
              </div>
            </div>
          </div>
        </div>
      </section>

      <!-- ************ 菜单 3：错词与进度 ************ -->
      <section v-else-if="activeView === 'mistakes'" class="vt-container">
        <div class="vt-page-header">
          <div style="display: flex; align-items: center; gap: 10px;">
            <button
              v-if="prefs.sidebarCollapsed"
              type="button"
              class="vt-btn vt-icon-only"
              title="显示侧边栏"
              @click="toggleSidebar"
            >
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="9" y1="3" x2="9" y2="21"/><path d="m14 9 3 3-3 3"/></svg>
            </button>
            <h1 class="vt-page-title">错词与记忆进度</h1>
          </div>
          <button type="button" class="vt-btn vt-btn-primary" @click="startMistakeDrill">
            专项练习错词
          </button>
        </div>

        <div class="vt-kpi-grid">
          <div class="vt-glass-card vt-kpi-card">
            <div class="vt-kpi-label">今日已学进度</div>
            <div class="vt-kpi-val vt-mono" style="color: var(--vt-accent);">
              {{ currentDeck?.todayLearned ?? 0 }} / {{ currentDeck?.dailyGoal ?? 30 }}
            </div>
          </div>
          <div class="vt-glass-card vt-kpi-card">
            <div class="vt-kpi-label">无感 SRS 已掌握</div>
            <div class="vt-kpi-val vt-mono" style="color: var(--vt-emerald);">{{ srsMastered }} 词</div>
          </div>
          <div class="vt-glass-card vt-kpi-card">
            <div class="vt-kpi-label">待强化错词</div>
            <div class="vt-kpi-val vt-mono" style="color: var(--char-err);">{{ mistakes.length }} 词</div>
          </div>
        </div>

        <div class="vt-glass-card" style="padding: 20px;">
          <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px;">
            <h2 style="font-size: 14.5px; font-weight: 700;">错词列表</h2>
            <button
              v-if="mistakes.length > 0"
              type="button"
              style="font-size: 12px; color: var(--vt-muted); text-decoration: underline;"
              @click="clearMistakeRecords"
            >
              清空
            </button>
          </div>

          <div v-if="mistakes.length === 0" style="padding: 36px 0; text-align: center; font-size: 13.5px; color: var(--vt-muted);">
            暂无错词记录
          </div>

          <div v-else style="display: flex; flex-direction: column; gap: 10px;">
            <div
              v-for="m in mistakes"
              :key="m.id"
              class="vt-glass-pill"
              style="padding: 12px 16px; display: flex; align-items: center; justify-content: space-between; gap: 12px;"
            >
              <div style="display: flex; flex-wrap: wrap; align-items: center; gap: 12px; font-size: 14px;">
                <span class="vt-mono" style="font-weight: 700;">{{ m.word }}</span>
                <span v-if="m.phonetic" class="vt-mono" style="font-size: 12.5px; color: var(--vt-muted);">{{ m.phonetic }}</span>
                <span>{{ m.defs.map(d => `${d.pos} ${d.text}`).join('  ') }}</span>
              </div>
              <span class="vt-count-badge danger" style="flex-shrink: 0;">错 {{ m.mistakeCount }} 次</span>
            </div>
          </div>
        </div>
      </section>

      <!-- ************ 菜单 4：系统设置 ************ -->
      <section v-else class="vt-container narrow">
        <div class="vt-page-header">
          <div style="display: flex; align-items: center; gap: 10px;">
            <button
              v-if="prefs.sidebarCollapsed"
              type="button"
              class="vt-btn vt-icon-only"
              title="显示侧边栏"
              @click="toggleSidebar"
            >
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="9" y1="3" x2="9" y2="21"/><path d="m14 9 3 3-3 3"/></svg>
            </button>
            <h1 class="vt-page-title">系统设置</h1>
          </div>
        </div>

        <div class="vt-stack">
          <!-- 1. 玻璃质感调节 -->
          <div class="vt-glass-card vt-settings-section">
            <h2 class="vt-settings-title">玻璃半透明质感调节</h2>
            <div class="vt-slider-grid">
              <div>
                <div style="display: flex; justify-content: space-between; font-size: 12.5px; margin-bottom: 6px;">
                  <span>玻璃着色浓度</span>
                  <span class="vt-mono">{{ prefs.glassAlpha }}%</span>
                </div>
                <input
                  v-model.number="prefs.glassAlpha"
                  type="range"
                  min="25"
                  max="92"
                  style="width: 100%;"
                  @change="persistSettings"
                />
              </div>

              <div>
                <div style="display: flex; justify-content: space-between; font-size: 12.5px; margin-bottom: 6px;">
                  <span>背景磨砂度</span>
                  <span class="vt-mono">{{ prefs.glassBlur }}px</span>
                </div>
                <input
                  v-model.number="prefs.glassBlur"
                  type="range"
                  min="0"
                  max="24"
                  style="width: 100%;"
                  @change="persistSettings"
                />
              </div>
            </div>
          </div>

          <!-- 2. 动态数据存储目录 -->
          <div class="vt-glass-card vt-settings-section">
            <h2 class="vt-settings-title">数据存储位置</h2>
            <div class="vt-path-row">
              <input v-model="storagePathInput" type="text" class="vt-input vt-mono" style="font-size: 12px;" />
              <button type="button" class="vt-btn" @click="browseStorageDirectory">更改目录...</button>
              <button type="button" class="vt-btn vt-btn-primary" @click="applyStorageDirectory">应用路径</button>
            </div>
            <div style="display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; font-size: 12.5px; color: var(--vt-muted);">
              <label style="display: inline-flex; align-items: center; gap: 8px; cursor: pointer;">
                <input v-model="migrateOnRelocate" type="checkbox" />
                <span>更改路径时自动迁移现有词库与离线音频</span>
              </label>
              <span class="vt-mono" style="color: var(--vt-accent);">已占用 {{ formatBytes(storageInfo.sizeBytes) }}</span>
            </div>
          </div>

          <!-- 3. Qwerty 原版音效与语音设置 -->
          <div class="vt-glass-card vt-settings-section">
            <h2 class="vt-settings-title">音效与语音</h2>

            <div class="vt-setting-row">
              <span>键盘敲击音效（内嵌 Qwerty 原版音频）</span>
              <div style="display: flex; align-items: center; gap: 8px;">
                <select
                  v-model="prefs.keySoundProfile"
                  class="vt-input"
                  @change="playKeySound(prefs.keySoundProfile); persistSettings()"
                >
                  <option v-for="opt in KEY_SOUND_OPTIONS" :key="opt.id" :value="opt.id">{{ opt.label }}</option>
                </select>
                <button type="button" class="vt-btn" @click="playKeySound(prefs.keySoundProfile)">🔊 试听</button>
              </div>
            </div>

            <div class="vt-setting-row bordered">
              <span>输错提示音效</span>
              <div style="display: flex; align-items: center; gap: 8px;">
                <select
                  v-model="prefs.errSoundProfile"
                  class="vt-input"
                  @change="playErrorSound(prefs.errSoundProfile); persistSettings()"
                >
                  <option v-for="opt in ERR_SOUND_OPTIONS" :key="opt.id" :value="opt.id">{{ opt.label }}</option>
                </select>
                <button type="button" class="vt-btn" @click="playErrorSound(prefs.errSoundProfile)">🔊 试听</button>
              </div>
            </div>

            <div class="vt-setting-row bordered">
              <span>默认发音口音（无离线原声时）</span>
              <div class="vt-segmented">
                <button
                  type="button"
                  :class="{ active: prefs.accentLang === 'en-US' }"
                  @click="prefs.accentLang = 'en-US'; persistSettings(); playWordPronunciation()"
                >
                  美音 US
                </button>
                <button
                  type="button"
                  :class="{ active: prefs.accentLang === 'en-GB' }"
                  @click="prefs.accentLang = 'en-GB'; persistSettings(); playWordPronunciation()"
                >
                  英音 UK
                </button>
              </div>
            </div>

            <div class="vt-setting-row bordered">
              <span>切换单词时自动朗读</span>
              <input v-model="prefs.autoSpeak" type="checkbox" class="vt-switch" @change="persistSettings" />
            </div>
          </div>

          <!-- 4. 跟打与纠错规则 -->
          <div class="vt-glass-card vt-settings-section">
            <h2 class="vt-settings-title">跟打规则与单词配色</h2>

            <div class="vt-setting-row">
              <span>输错惩罚策略</span>
              <div class="vt-segmented">
                <button
                  type="button"
                  :class="{ active: prefs.penaltyMode === 'reset' }"
                  @click="prefs.penaltyMode = 'reset'; persistSettings()"
                >
                  一错重来
                </button>
                <button
                  type="button"
                  :class="{ active: prefs.penaltyMode === 'keep' }"
                  @click="prefs.penaltyMode = 'keep'; persistSettings()"
                >
                  仅提示错误（保留已打）
                </button>
              </div>
            </div>

            <div class="vt-setting-row bordered">
              <span>单词色彩样式</span>
              <div class="vt-segmented">
                <button
                  type="button"
                  :class="{ active: prefs.wordColorStyle === 'colorful' }"
                  @click="prefs.wordColorStyle = 'colorful'; persistSettings()"
                >
                  元音炫彩
                </button>
                <button
                  type="button"
                  :class="{ active: prefs.wordColorStyle === 'gradient' }"
                  @click="prefs.wordColorStyle = 'gradient'; persistSettings()"
                >
                  流光渐变
                </button>
                <button
                  type="button"
                  :class="{ active: prefs.wordColorStyle === 'classic' }"
                  @click="prefs.wordColorStyle = 'classic'; persistSettings()"
                >
                  纯净经典
                </button>
              </div>
            </div>

            <div class="vt-setting-row bordered">
              <span>短语含空格跟打校验（如 give up）</span>
              <input v-model="prefs.requireSpaceKey" type="checkbox" class="vt-switch" @change="persistSettings" />
            </div>
          </div>
        </div>
      </section>
    </div>

    <!-- ======================= 弹窗 1：每日学习方案 ======================= -->
    <div v-if="planModal.open" class="vt-modal-backdrop" @click="planModal.open = false">
      <div class="vt-glass-card vt-modal" @click.stop>
        <div class="vt-modal-head">
          <h3 style="font-size: 16px; font-weight: 700;">学习方案 — {{ planModal.deckName }}</h3>
          <button type="button" style="opacity: 0.75;" @click="planModal.open = false">✕</button>
        </div>

        <div class="vt-modal-body">
          <div class="vt-glass-pill" style="padding: 12px 14px; display: flex; justify-content: space-between; font-size: 12.5px; color: var(--vt-muted);">
            <span>总词数：{{ planModal.totalWords }} 词</span>
            <span>剩余未学：{{ Math.max(0, planModal.totalWords - planModal.learnedWords) }} 词</span>
          </div>

          <div>
            <div style="display: flex; justify-content: space-between; margin-bottom: 8px; font-size: 13.5px;">
              <span style="font-weight: 500;">每天新学词数</span>
              <span class="vt-mono" style="font-weight: 700; color: var(--vt-accent);">{{ planModal.dailyGoal }} 词 / 天</span>
            </div>
            <input v-model.number="planModal.dailyGoal" type="range" min="10" max="200" step="5" style="width: 100%;" />
          </div>

          <div>
            <label style="display: block; margin-bottom: 6px; font-size: 13.5px; font-weight: 500;">出词顺序</label>
            <select v-model="planModal.order" class="vt-input" style="width: 100%;">
              <option value="seq">按原组卡顺序学习</option>
              <option value="random">随机乱序学习</option>
            </select>
          </div>

          <div class="vt-glass-pill" style="padding: 14px 16px;">
            <div style="font-weight: 700; font-size: 14px; color: var(--vt-accent);">
              预计 {{ calcRemainingDays(planModal.totalWords, planModal.learnedWords, planModal.dailyGoal) }} 天学完整个词库
            </div>
            <div style="font-size: 12.5px; color: var(--vt-muted); margin-top: 4px;">
              预计完结日期：{{ formatFinishDate(calcRemainingDays(planModal.totalWords, planModal.learnedWords, planModal.dailyGoal)) }}
            </div>
          </div>
        </div>

        <div class="vt-modal-foot">
          <button type="button" class="vt-btn" @click="planModal.open = false">取消</button>
          <button type="button" class="vt-btn vt-btn-primary" @click="savePlanDialog">保存方案</button>
        </div>
      </div>
    </div>

    <!-- ======================= 弹窗 2：导入 .apkg 组卡包字段映射与学习方案 ======================= -->
    <div v-if="importModal.open && importModal.inspection" class="vt-modal-backdrop" @click="!importModal.busy && (importModal.open = false)">
      <div class="vt-glass-card vt-modal" style="max-width: 540px;" @click.stop>
        <div class="vt-modal-head">
          <h3 style="font-size: 16px; font-weight: 700;">导入组卡资源 (.apkg)</h3>
          <button type="button" :disabled="importModal.busy" style="opacity: 0.75;" @click="importModal.open = false">✕</button>
        </div>

        <div class="vt-modal-body">
          <div class="vt-glass-pill" style="padding: 12px 14px; display: flex; justify-content: space-between; font-size: 12.5px; color: var(--vt-muted);">
            <span>识别卡片：{{ importModal.inspection.totalNotes }} 条</span>
            <span>离线发音：{{ importModal.inspection.audioCount }} 个音频</span>
          </div>

          <div>
            <label style="display: block; margin-bottom: 6px; font-size: 13px; font-weight: 600;">词库名称</label>
            <input v-model="importModal.deckName" type="text" class="vt-input" style="width: 100%;" />
          </div>

          <div>
            <label style="display: block; margin-bottom: 6px; font-size: 13px; font-weight: 600;">卡片类型</label>
            <div class="vt-segmented" style="width: 100%; justify-content: space-between;">
              <button
                type="button"
                style="flex: 1;"
                :class="{ active: importModal.deckType === 'vocab' }"
                @click="importModal.deckType = 'vocab'"
              >
                单词 / 短语
              </button>
              <button
                type="button"
                style="flex: 1;"
                :class="{ active: importModal.deckType === 'cloze' }"
                @click="importModal.deckType = 'cloze'"
              >
                语法填空 (Cloze)
              </button>
              <button
                type="button"
                style="flex: 1;"
                :class="{ active: importModal.deckType === 'sentence' }"
                @click="importModal.deckType = 'sentence'"
              >
                长难句精读
              </button>
            </div>
          </div>

          <div class="vt-field-grid">
            <div>
              <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">
                {{ importTargetFieldLabel }}
              </label>
              <select v-model.number="importModal.mapping.word" class="vt-input" style="width: 100%; font-size: 12px;">
                <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                  [{{ f.index }}] {{ f.name }} ({{ f.sample }})
                </option>
              </select>
            </div>

            <template v-if="importModal.deckType === 'cloze'">
              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">题目要求 (Rubric)</label>
                <select v-model="importModal.mapping.rubric" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">无</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>
              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">候选词字段 (Choices)</label>
                <select v-model="importModal.mapping.choices" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">无</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>
              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">单元 / 章节 (Unit)</label>
                <select v-model="importModal.mapping.unit" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">无</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>
              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">配图字段 (Image)</label>
                <select v-model="importModal.mapping.image" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">自动嗅探</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>
              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">听力原文 (AudioText)</label>
                <select v-model="importModal.mapping.audioText" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">无</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>
            </template>

            <template v-else-if="importModal.deckType === 'sentence'">
              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">译文 / 结构解析字段</label>
                <select v-model="importModal.mapping.meaning" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">自动合并其余字段</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>
              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">音频字段</label>
                <select v-model="importModal.mapping.audio" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">自动嗅探 / 系统语音</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>
            </template>

            <template v-else>
              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">音标字段</label>
                <select v-model="importModal.mapping.phonetic" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">无音标</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>

              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">中文释义字段</label>
                <select v-model="importModal.mapping.meaning" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">无释义</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>

              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">离线发音字段</label>
                <select v-model="importModal.mapping.audio" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">自动嗅探 / 系统语音</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>

              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">英文例句字段</label>
                <select v-model="importModal.mapping.exampleEn" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">不导入例句</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>

              <div>
                <label style="display: block; margin-bottom: 4px; font-size: 12px; color: var(--vt-muted);">中文例句字段</label>
                <select v-model="importModal.mapping.exampleZh" class="vt-input" style="width: 100%; font-size: 12px;">
                  <option :value="null">无例句翻译</option>
                  <option v-for="f in importModal.inspection.fields" :key="f.index" :value="f.index">
                    [{{ f.index }}] {{ f.name }}
                  </option>
                </select>
              </div>
            </template>
          </div>

          <div class="vt-field-grid">
            <div>
              <label style="display: block; margin-bottom: 6px; font-size: 13px; font-weight: 600;">每日学习词数</label>
              <input v-model.number="importModal.dailyGoal" type="number" min="5" max="500" class="vt-input" style="width: 100%;" />
            </div>
            <div>
              <label style="display: block; margin-bottom: 6px; font-size: 13px; font-weight: 600;">出词顺序</label>
              <select v-model="importModal.order" class="vt-input" style="width: 100%;">
                <option value="seq">顺序学习</option>
                <option value="random">随机乱序</option>
              </select>
            </div>
          </div>

          <div class="vt-glass-pill" style="padding: 12px 14px; font-size: 12.5px; color: var(--vt-accent);">
            预计 {{ calcRemainingDays(importModal.inspection.totalNotes, 0, importModal.dailyGoal) }} 天学完（{{ formatFinishDate(calcRemainingDays(importModal.inspection.totalNotes, 0, importModal.dailyGoal)) }} 完成）
          </div>
        </div>

        <div class="vt-modal-foot">
          <button type="button" class="vt-btn" :disabled="importModal.busy" @click="importModal.open = false">取消</button>
          <button type="button" class="vt-btn vt-btn-primary" :disabled="importModal.busy" @click="confirmImportApkg">
            {{ importModal.busy ? '正在解包词库与离线音频…' : '导入并生成计划' }}
          </button>
        </div>
      </div>
    </div>

    <!-- 轻量反馈提示 -->
    <div v-if="toastMessage" class="vt-glass-card vt-toast">
      {{ toastMessage }}
    </div>
  </div>
</template>
