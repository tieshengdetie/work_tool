import { createApp } from 'vue'
import './style.css'
import './theme'

async function start(): Promise<void> {
  const view = new URLSearchParams(location.search).get('view') ?? 'panel'
  for (const name of ['floating', 'launcher', 'screenshot']) {
    document.body.classList.toggle(`${name}-body`, view === name)
    document.documentElement.classList.toggle(`${name}-root`, view === name)
  }
  const { default: Root } = view === 'floating' ? await import('./components/FloatingButton.vue')
    : view === 'launcher' ? await import('./components/Launcher.vue')
    : view === 'plugin' || view === 'screenshot' ? await import('./components/RuntimeWorkspace.vue') : await import('./App.vue')
  createApp(Root).mount('#app')
}
void start()
