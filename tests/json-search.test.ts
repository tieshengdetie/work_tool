import { describe, expect, it } from 'vitest'
import { searchJson } from '../plugins/sdk/json-search'

const defaults = { caseSensitive: false, wholeWord: false, regex: false }
const targets = [
  { id: 'key', text: '"famous"' },
  { id: 'value', text: '"famous Famous"' },
  { id: 'nested', text: '"very famous, famously"' },
]

describe('JSON editor search', () => {
  it('counts case-insensitive substring matches and applies each toggle independently', () => {
    expect(searchJson('famous', defaults, targets).matches).toHaveLength(5)
    expect(searchJson('famous', { ...defaults, caseSensitive: true }, targets).matches).toHaveLength(4)
    expect(searchJson('famous', { ...defaults, wholeWord: true }, targets).matches).toHaveLength(4)
  })

  it('matches literal punctuation and limits matches to the selected offsets', () => {
    const source = [{ id: 'source', text: 'a.b axb a.b' }]
    expect(searchJson('a.b', defaults, source).matches.map(match => match.start)).toEqual([0, 8])
    expect(searchJson('a.b', defaults, source, new Map([['source', { start: 1, end: 11 }]])).matches.map(match => match.start)).toEqual([8])
  })

  it('handles invalid patterns and zero-length Unicode matches', () => {
    const source = [{ id: 'source', text: '😀f' }]
    const options = { ...defaults, regex: true }
    expect(searchJson('[', options, source)).toMatchObject({ matches: [], error: '无效的正则表达式' })
    expect(searchJson('(?=.)', options, source).matches.map(match => [match.start, match.end])).toEqual([[0, 0], [2, 2]])
    expect(searchJson('', options, source)).toMatchObject({ matches: [], error: '' })
  })
})
