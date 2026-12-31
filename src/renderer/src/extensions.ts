import { invoke, isTauri } from '@tauri-apps/api/core'
import { parseHttpUrl } from '../../shared/http-url'

export type InputRule = { kind: 'json-container' | 'image-url'; maxBytes: number } | { kind: 'text-prefix'; prefix: string; maxBytes: number }
export interface Feature { id: string; name: string; aliases: string[]; input?: InputRule | null }
export interface Manifest { id: string; name: string; version: string; description: string; category: string; permissions: string[]; features: Feature[] }
export interface Listing { manifest: Manifest; iconUrl: string; source: 'official' | 'local'; installed: boolean; enabled: boolean; catalogVersion: string | null; running: number; sizeBytes?: number | null; remoteAvailable?: boolean }
export interface Initialization { manifest: Manifest; iconUrl: string; feature: string; input: string | null; url: string; detached: boolean; pinned: boolean }
export interface Entry { key: string; plugin: Listing; feature: Feature }

export const packages = {
  list: () => isTauri() ? invoke<Listing[]>('plugin_catalog') : Promise.resolve([]),
  refresh: () => invoke<number>('plugin_refresh_catalog'),
  install: (id: string, path?: string, digest?: string) => invoke<void>('plugin_install', { id, path, digest }),
  inspect: () => invoke<[string, Listing, string] | null>('plugin_inspect'),
  manage: (id: string, action: 'enable' | 'disable' | 'uninstall') => invoke<void>('plugin_manage', { id, action }),
  clear: (id: string) => invoke<void>('plugin_clear_data', { id }),
  open: (entry: Entry, text?: string, detached = false) => invoke<void>('launch_application', { id: entry.plugin.manifest.id, feature: entry.feature.id, text, detached }),
  management: (page?: string) => invoke<void>('open_management', { page }),
}
export function entries(list: Listing[]): Entry[] {
  return list.filter(plugin => plugin.installed && plugin.enabled).flatMap(plugin => plugin.manifest.features.map(feature => ({ key: `${plugin.manifest.id}/${feature.id}`, plugin, feature })))
}
export function keywordMatch(entry: Entry, query: string): boolean {
  const normalized = query.trim().toLocaleLowerCase()
  return [entry.feature.name, ...entry.feature.aliases].some(value => value.toLocaleLowerCase().includes(normalized))
}
export function inputMatches(index: Entry[], text: string): Entry[] {
  const bytes = new TextEncoder().encode(text).length
  let json: boolean | undefined
  let image: boolean | undefined
  return index.filter(({ feature: { input } }) => {
    if (!input || bytes > input.maxBytes) return false
    if (input.kind === 'text-prefix') return text.trimStart().startsWith(input.prefix)
    if (input.kind === 'image-url') {
      image ??= /\.(?:jpg|jpeg|png|webp|gif|bmp|svg)$/i.test(parseHttpUrl(text)?.pathname ?? '')
      return image
    }
    if (json === undefined) {
      const candidate = text.trim()
      try { json = /^[{[]/.test(candidate) && JSON.parse(candidate) !== null } catch { json = false }
    }
    return json
  })
}
export function reason(error: unknown): string { return typeof error === 'string' ? error : error instanceof Error ? error.message : '操作失败，请重试' }
