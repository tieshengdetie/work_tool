import { createApp, type Component } from 'vue'
import { activation } from './index'
import { installPageActivity } from './page-activity'
import './plugin.css'

export async function mount(root: Component): Promise<void> {
  const current = await activation()
  void installPageActivity()
  createApp(root, { feature: current.feature, input: current.input, detached: true }).mount('#app')
}
