import { invoke, isTauri } from '@tauri-apps/api/core'

export const APP_ICON_BATCH_SIZE = 16

export interface InstalledApp {
  id: string
  name: string
  aliases: string[]
}

export const installedApps = {
  list: () => isTauri() ? invoke<InstalledApp[]>('list_installed_apps') : Promise.resolve([]),
  icons: (ids: string[]) => invoke<Record<string, string>>('installed_app_icons', { ids }),
  open: (id: string) => invoke<void>('open_installed_app', { id }),
}

const normalize = (value: string) => value.normalize('NFKC').trim().toLocaleLowerCase()

export function searchInstalledApps(apps: InstalledApp[], input: string): InstalledApp[] {
  const query = normalize(input)
  if (!query) return []
  const words = query.split(/\s+/)
  return apps.flatMap(app => {
    const name = normalize(app.name)
    const aliases = app.aliases.map(normalize)
    const labels = [name, ...aliases]
    if (!words.every(word => labels.some(label => label.includes(word)))) return []
    const rank = name === query ? 0 : aliases.includes(query) ? 1 : name.startsWith(query) ? 2 : 3
    return [{ app, rank }]
  }).sort((a, b) => a.rank - b.rank).map(({ app }) => app)
}
