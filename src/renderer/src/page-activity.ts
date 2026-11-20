import { onScopeDispose, readonly, ref, watch } from 'vue'
import { isTauri } from '@tauri-apps/api/core'
import { desktop } from './api'

// One shared activity source per WebView. A background window keeps its draft,
// but performs no periodic work until the user returns to it.
const active = ref(false)
export const pageActive = readonly(active)
export async function installPageActivity(): Promise<() => void> {
  let revision = 0, disposed = false
  let nativeActive = !isTauri()
  const update = (): void => { active.value = !disposed && nativeActive && !document.hidden }
  const setNative = (value: boolean): void => { revision++; nativeActive = value; update() }
  const focus = (): void => setNative(true)
  const blur = (): void => setNative(false)
  const stop = desktop.onWindowActivity(setNative)
  window.addEventListener('focus', focus)
  window.addEventListener('blur', blur)
  document.addEventListener('visibilitychange', update)
  const request = revision
  if (isTauri()) {
    const result = await desktop.windowActivity()
    if (!disposed && revision === request && result.ok) nativeActive = result.data
  }
  update()
  return () => {
    disposed = true; update(); stop()
    window.removeEventListener('focus', focus)
    window.removeEventListener('blur', blur)
    document.removeEventListener('visibilitychange', update)
  }
}

export function useActiveInterval(callback: () => void, delay: number): void {
  let timer: ReturnType<typeof setInterval> | undefined
  const stop = (): void => { clearInterval(timer); timer = undefined }
  const unwatch = watch(pageActive, value => {
    stop()
    if (value) { callback(); timer = setInterval(callback, delay) }
  }, { immediate: true, flush: 'sync' })
  onScopeDispose(() => { unwatch(); stop() })
}
