import { request, unwrap } from '../sdk'

export interface WordDef {
  pos: string
  cls: string
  text: string
}

export interface WordExample {
  en: string
  zh: string
}

export type DeckType = 'vocab' | 'cloze' | 'sentence'

export interface AnalysisSection {
  label: string
  html: string
  text?: string
}

export interface CardMeta {
  category: string
  unit: string
  rubric: string
  prefix: string
  answer: string
  suffix: string
  choices: string[]
  imageFile: string | null
  audioText: string
  analysis: string
  badges?: string[]
  tip?: string
  sections?: AnalysisSection[]
}

export interface StudyWord {
  id: number
  deckId: string
  word: string
  phonetic: string
  defs: WordDef[]
  examples: WordExample[]
  audioFile: string | null
  mistakeCount: number
  srsStage: number
  meta?: CardMeta
}

export interface DeckSummary {
  id: string
  name: string
  deckType?: DeckType
  totalWords: number
  learnedWords: number
  dailyGoal: number
  order: 'seq' | 'random'
  todayLearned: number
}

export interface FieldPreview {
  index: number
  name: string
  sample: string
}

export interface FieldMapping {
  word: number
  phonetic: number | null
  meaning: number | null
  audio: number | null
  exampleEn: number | null
  exampleZh: number | null
  rubric?: number | null
  choices?: number | null
  unit?: number | null
  category?: number | null
  image?: number | null
  audioText?: number | null
}

export interface ApkgInspection {
  path: string
  fileName: string
  suggestedDeckName: string
  deckType?: DeckType
  totalNotes: number
  audioCount: number
  fields: FieldPreview[]
  suggestedMapping: FieldMapping
}

export interface VocabPreferences {
  isLightMode?: boolean
  glassAlpha?: number
  glassBlur?: number
  keySoundProfile?: string
  errSoundProfile?: string
  accentLang?: 'en-US' | 'en-GB'
  autoSpeak?: boolean
  penaltyMode?: 'reset' | 'keep'
  wordColorStyle?: 'colorful' | 'gradient' | 'classic'
  requireSpaceKey?: boolean
  activeDeckId?: string
  learnMode?: 'look' | 'listen'
  sidebarCollapsed?: boolean
}

export interface VocabSnapshot {
  decks: DeckSummary[]
  mistakes: StudyWord[]
  srsMastered: number
  srsLearning: number
  settings: VocabPreferences
  storage: {
    path: string
    defaultPath: string
    sizeBytes: number
  }
  importedDeckId?: string
  importedCount?: number
}

export const vocabApi = {
  snapshot: async () => unwrap(await request<VocabSnapshot>('native.vocab.snapshot')),
  queue: async (deckId: string, mode: 'plan' | 'mistakes' = 'plan') =>
    unwrap(await request<StudyWord[]>('native.vocab.queue', { deckId, mode })),
  record: async (wordId: number, hadError: boolean, peeked: boolean) =>
    unwrap(await request<VocabSnapshot>('native.vocab.record', { wordId, hadError, peeked })),
  updatePlan: async (deckId: string, dailyGoal: number, order: 'seq' | 'random') =>
    unwrap(await request<VocabSnapshot>('native.vocab.update_plan', { deckId, dailyGoal, order })),
  deleteDeck: async (deckId: string) =>
    unwrap(await request<VocabSnapshot>('native.vocab.delete_deck', { deckId })),
  clearMistakes: async () =>
    unwrap(await request<VocabSnapshot>('native.vocab.clear_mistakes')),
  saveSettings: async (settings: VocabPreferences) =>
    unwrap(await request<void>('native.vocab.save_settings', { settings: { ...settings } })),
  pickApkg: async () =>
    unwrap(await request<ApkgInspection | null>('native.vocab.pick_apkg')),
  importApkg: async (payload: {
    path: string
    deckName: string
    deckType: DeckType
    dailyGoal: number
    order: 'seq' | 'random'
    mapping: FieldMapping
  }) => unwrap(await request<VocabSnapshot>('native.vocab.import_apkg', {
    ...payload,
    mapping: { ...payload.mapping },
  })),
  pickStorageDir: async () =>
    unwrap(await request<string | null>('native.vocab.pick_storage_dir')),
  setStorageDir: async (path: string, migrate: boolean) =>
    unwrap(await request<VocabSnapshot>('native.vocab.set_storage_dir', { path, migrate })),
  wordAudio: async (deckId: string, audioFile: string) =>
    unwrap(await request<string | null>('native.vocab.word_audio', { deckId, audioFile })),
  wordImage: async (deckId: string, imageFile: string) =>
    unwrap(await request<string | null>('native.vocab.word_image', { deckId, imageFile })),
}

export {
  advanceTypingCursor,
  calcRemainingDays,
  formatBytes,
  formatFinishDate,
} from './logic'
