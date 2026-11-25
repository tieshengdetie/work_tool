import { createApp } from 'vue'
import { installPageActivity } from './page-activity'
import './style.css'

async function start(): Promise<void> {
  const view = new URLSearchParams(location.search).get('view') ?? 'panel'
  for (const name of ['floating', 'launcher']) {
    document.body.classList.toggle(`${name}-body`, view === name)
    document.documentElement.classList.toggle(`${name}-root`, view === name)
  }
  const activity = installPageActivity()
  const { default: Root } = view === 'floating' ? await import('./components/FloatingButton.vue')
    : view === 'launcher' ? await import('./components/Launcher.vue')
    : view === 'plugin' ? await import('./components/RuntimeWorkspace.vue') : await import('./App.vue')
  const app = createApp(Root)
  app.onUnmount(() => { void activity.then(stop => stop()) })
  app.mount('#app')
}
void start()
