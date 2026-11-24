import { createApp, type Component } from 'vue'
import { activation, workspace } from './index'
import { installPageActivity } from './page-activity'
import './plugin.css'

export async function mount(root: Component): Promise<void> {
  const current = await activation()
  void installPageActivity()
  window.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !event.defaultPrevented && !event.isComposing) void workspace.back()
  })
  createApp(root, { feature: current.feature, input: current.input, detached: true }).mount('#app')
}
