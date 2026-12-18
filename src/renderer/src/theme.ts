import { ref } from 'vue'

const key = 'worktool.theme'
type Theme = 'light' | 'dark'
export const theme = ref<Theme>('light')

function apply(value: unknown) {
  theme.value = value === 'dark' ? 'dark' : 'light'
  document.documentElement.dataset.theme = theme.value
}

export function setTheme(value: Theme) {
  apply(value)
  try { localStorage.setItem(key, value) } catch { /* Keep this window usable without storage. */ }
}

// All host WebViews share storage. Sandboxed plugin documents only receive the theme via their port.
try { apply(localStorage.getItem(key)) } catch { apply(null) }
window.addEventListener('storage', event => {
  if (event.key === key || event.key === null) apply(event.newValue)
})
