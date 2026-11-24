import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Result } from '../../shared/types'
import { createDesktop } from '../../shared/client'
export { initialState } from '../../shared/client'

async function call<T>(command: string, args?: Record<string, unknown>): Promise<Result<T>> {
  if (!isTauri()) return { ok: false, error: '请在桌面应用中使用此功能；浏览器仅供界面预览' }
  try { return { ok: true, data: await invoke<T>(command, args) } }
  catch (error) { return { ok: false, error: typeof error === 'string' ? error : '操作失败，请重试' } }
}
function subscribe<T>(name: string, callback: (payload: T) => void): () => void {
  let disposed = false
  let unlisten: (() => void) | undefined
  if (isTauri()) void listen<T>(name, event => callback(event.payload)).then(stop => {
    if (disposed) stop(); else unlisten = stop
  }).catch(() => {})
  return () => { disposed = true; unlisten?.() }
}
export const desktop = createDesktop(call, subscribe, isTauri)
export function unwrap<T>(result: Result<T>): T { if (!result.ok) throw new Error(result.error); return result.data }
