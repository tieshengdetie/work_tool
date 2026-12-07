import { describe, expect, test } from 'vitest'
import manifest from '../plugins/image-preview/manifest.json'
import { entries, inputMatches, keywordMatch, type Feature, type Listing } from '../src/renderer/src/extensions'
import { parseHttpUrl } from '../src/shared/http-url'
import fixtures from './fixtures/input-matching.json'

const plugin: Listing = {
  manifest: { ...manifest, features: manifest.features as Feature[] },
  source: 'official', installed: true, enabled: true, catalogVersion: manifest.version, running: 0, iconUrl: '',
}

describe('launcher input rules', () => {
  test.each(fixtures)('$name', ({ kind, maxBytes, text, matches }) => {
    if (kind !== 'image-url' && kind !== 'json-container') throw new Error(`Unknown input rule ${kind}`)
    const feature: Feature = { id: 'match', name: 'Match', aliases: [], input: { kind, maxBytes } }
    expect(inputMatches([{ key: 'test/match', plugin, feature }], text).length).toBe(matches ? 1 : 0)
  })

  test('image preview can be searched and matched while installed and enabled', () => {
    const [preview] = entries([plugin])
    expect(keywordMatch(preview, '图片预览')).toBe(true)
    expect(keywordMatch(preview, 'image preview')).toBe(true)
    expect(inputMatches([preview], 'https://example.com/photo.png')).toEqual([preview])
    expect(entries([{ ...plugin, installed: false }, { ...plugin, enabled: false }])).toEqual([])
  })

  test('a manual preview address may have no image extension', () => {
    expect(parseHttpUrl(' https://example.com/download?file=photo.png ')?.pathname).toBe('/download')
    expect(parseHttpUrl('javascript:alert(1)')).toBeUndefined()
  })
})
