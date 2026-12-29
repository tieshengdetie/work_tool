export function calcRemainingDays(totalWords: number, learnedWords: number, dailyGoal: number): number {
  const remain = Math.max(0, totalWords - learnedWords)
  return Math.ceil(remain / Math.max(1, dailyGoal))
}

export function formatFinishDate(daysFromToday: number, baseDate = new Date()): string {
  const d = new Date(baseDate.getFullYear(), baseDate.getMonth(), baseDate.getDate())
  d.setDate(d.getDate() + Math.max(0, daysFromToday))
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

export function advanceTypingCursor(
  targetWord: string,
  currentCursor: number,
  typedChar: string,
  requireSpaceKey: boolean,
): { matched: boolean; nextCursor: number; completed: boolean } {
  const expected = targetWord[currentCursor]
  if (!expected) return { matched: false, nextCursor: currentCursor, completed: true }
  if (typedChar.toLowerCase() !== expected.toLowerCase()) {
    return { matched: false, nextCursor: currentCursor, completed: false }
  }
  let next = currentCursor + 1
  if (!requireSpaceKey) {
    while (targetWord[next] === ' ') next++
  }
  return {
    matched: true,
    nextCursor: next,
    completed: next >= targetWord.length,
  }
}
