import { createApp } from 'vue'
import { isTauri } from '@tauri-apps/api/core'
import { installPageActivity } from './page-activity'
import { hasUnsavedJson } from './json-session'
import './style.css'

async function start(): Promise<void> {
  const view = new URLSearchParams(location.search).get('view') ?? 'panel'
  for (const name of ['floating', 'launcher']) {
    document.body.classList.toggle(`${name}-body`, view === name)
    document.documentElement.classList.toggle(`${name}-root`, view === name)
  }
  const stopActivity = await installPageActivity()
  let stopClose: (() => void) | undefined
  if (isTauri() && view !== 'floating' && view !== 'launcher') {
    const { getCurrentWindow } = await import('@tauri-apps/api/window')
    stopClose = await getCurrentWindow().onCloseRequested(event => {
      if (hasUnsavedJson() && !window.confirm('关闭窗口将清除本次 JSON 编辑草稿，是否继续？')) event.preventDefault()
    })
  }
  const { default: Root } = view === 'floating' ? await import('./components/FloatingButton.vue')
    : view === 'launcher' ? await import('./components/Launcher.vue')
    : view === 'plugin' ? await import('./components/DetachedPlugin.vue') : await import('./App.vue')
  const app = createApp(Root)
  app.onUnmount(() => { stopActivity(); stopClose?.() })
  app.mount('#app')
}
void start()
