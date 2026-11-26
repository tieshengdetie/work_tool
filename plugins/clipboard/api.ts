import { request, unwrap } from '../sdk'
import type { DoubleTapKey } from '../../src/shared/types'

export type Category = 'all' | 'text' | 'image' | 'files' | 'starred'
export type ContentType = 'text' | 'image' | 'files'
export type Action = 'copy' | 'paste'
export interface Preferences {
  recording: boolean
  maxItems: number
  maxMib: number
  enter: Action
  doubleClick: Action
  separator: string
}
export interface Shortcuts {
  history: string | null
  floating: string | null
  doubleTap: { key: DoubleTapKey | null; floating: boolean }
}
export interface Entry {
  id: string
  kind: ContentType
  time: number
  title: string
  starred: boolean
  count: number
  width: number
  height: number
}
export interface Detail {
  text?: string
  image?: string
  paths?: string[]
  missing?: string[]
}
export interface Listing {
  entries: Entry[]
  preferences: Preferences
  shortcuts: Shortcuts
  error: string
  shortcutError: string
}
export const defaults: Preferences = {
  recording: false, maxItems: 500, maxMib: 128, enter: 'paste', doubleClick: 'paste', separator: '\n',
}
export async function call<T>(operation: string, args: Record<string, unknown> = {}): Promise<T> {
  return unwrap(await request<T>('native.clipboard.' + operation, args))
}
