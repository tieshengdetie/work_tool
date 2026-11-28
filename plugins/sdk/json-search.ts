export type TextRange = { start: number; end: number }
export type SearchTarget = { id: string; text: string; path?: string[] }
export type SearchMatch = TextRange & { index: number; target: SearchTarget }
export type SearchScope = ReadonlyMap<string, TextRange>

type SearchOptions = { caseSensitive: boolean; wholeWord: boolean; regex: boolean }

function isWordCharacter(character: string): boolean {
  return /[\p{L}\p{M}\p{N}_]/u.test(character)
}

export function searchJson(query: string, options: SearchOptions, targets: SearchTarget[], scope?: SearchScope) {
  const matches: SearchMatch[] = []
  const byTarget = new Map<string, SearchMatch[]>()
  if (!query) return { matches, byTarget, error: '' }

  const pattern = options.regex ? query : query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  let expression: RegExp
  try {
    expression = new RegExp(pattern, options.caseSensitive ? 'gu' : 'giu')
  } catch {
    return { matches, byTarget, error: '无效的正则表达式' }
  }

  for (const target of targets) {
    const range = scope?.get(target.id)
    if (scope && !range) continue
    const { text } = target
    const scopedMatches: SearchMatch[] = []
    for (const match of text.matchAll(expression)) {
      const start = match.index
      const end = start + match[0].length
      if (range && (start < range.start || end > range.end)) continue
      // Inspect complete code points on either side, including supplementary-plane letters.
      if (options.wholeWord && (isWordCharacter([...text.slice(Math.max(0, start - 2), start)].pop() ?? '')
        || isWordCharacter(String.fromCodePoint(text.codePointAt(end) ?? 0)))) continue
      const result = { start, end, target, index: matches.length }
      matches.push(result)
      scopedMatches.push(result)
    }
    if (scopedMatches.length) byTarget.set(target.id, scopedMatches)
  }
  return { matches, byTarget, error: '' }
}
