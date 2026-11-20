// Only raw text survives a plugin switch. No parsed tree, DOM, images or disk copy.
let draft: string | null = null
const editors = new Set<() => boolean>()
export function takeJsonDraft(): string | null { const value = draft; draft = null; return value }
export function rememberJsonDraft(value: string): void { draft = value.trim() ? value : null }
export function registerJsonEditor(dirty: () => boolean): () => void { editors.add(dirty); return () => editors.delete(dirty) }
export function hasUnsavedJson(): boolean { return draft !== null || [...editors].some(dirty => dirty()) }
