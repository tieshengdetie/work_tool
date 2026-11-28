import { computed, onScopeDispose, ref, watch } from 'vue'
import { storage, unwrap, worker } from '../sdk'
import { cacheNeedsRefresh, forecastDays, type CachedForecast, type City, type Forecast } from './forecast'

const selectionKey = 'selected-city'
const locationKey = 'last-located-city'
const cacheKey = (city: City) => `qweather.${city.id}`
const message = (error: unknown) => error instanceof Error ? error.message : '未知错误'

export interface Settings {
  host: string
  developerId: string
  projectId: string
  credentialId: string
  hasPrivateKey: boolean
  hasAmapKey: boolean
}

export type SettingsForm = Omit<Settings, 'hasPrivateKey' | 'hasAmapKey'> & {
  privateKey: string
  amapKey: string
  clearAmap: boolean
}

export function useWeather() {
  const query = ref('')
  const cities = ref<City[]>([])
  const searchStatus = ref<'idle' | 'loading' | 'done' | 'error'>('idle')
  const searchError = ref('')
  const city = ref<City | null>(null)
  const cache = ref<CachedForecast | null>(null)
  const now = ref(Date.now())
  const loading = ref(false)
  const forecastError = ref('')
  const storageError = ref('')
  const settings = ref<Settings | null>(null)
  const settingsError = ref('')
  const settingsBusy = ref(false)
  const showSettings = ref(false)
  const locating = ref(false)
  const locationError = ref('')
  const located = ref(false)
  const rows = computed(() => cache.value ? forecastDays(cache.value, now.value) : [])
  let searchTimer: ReturnType<typeof setTimeout> | undefined
  let searchRevision = 0
  let cityRevision = 0
  let locationRevision = 0
  let selectionWrite = Promise.resolve()

  function resetSearch(): void {
    searchRevision++
    clearTimeout(searchTimer)
    cities.value = []
    searchStatus.value = 'idle'
    searchError.value = ''
  }

  async function search(): Promise<void> {
    resetSearch()
    const name = query.value.trim()
    if (!name) return
    const revision = searchRevision
    searchStatus.value = 'loading'
    try {
      const results = unwrap(await worker.call<City[]>('search', { name }))
      if (revision !== searchRevision) return
      cities.value = results
      searchStatus.value = 'done'
    } catch (error) {
      if (revision !== searchRevision) return
      searchError.value = message(error)
      searchStatus.value = 'error'
    }
  }

  watch(query, () => {
    resetSearch()
    if (!query.value.trim()) return
    searchStatus.value = 'loading'
    searchTimer = setTimeout(() => void search(), 250)
  }, { flush: 'sync' })

  function updateClock(): void {
    now.value = Date.now()
  }

  async function fetchForecast(selected: City, revision: number): Promise<void> {
    loading.value = true
    forecastError.value = ''
    try {
      const forecast = unwrap(await worker.call<Forecast>('forecast', { ...selected }))
      if (revision !== cityRevision) return
      updateClock()
      const result = { savedAt: now.value, forecast }
      cache.value = result
      try {
        unwrap(await storage.set(cacheKey(selected), result))
      } catch (error) {
        if (revision === cityRevision) storageError.value = `无法保存天气缓存 · ${message(error)}`
      }
    } catch (error) {
      if (revision === cityRevision) forecastError.value = message(error)
    } finally {
      if (revision === cityRevision) {
        updateClock()
        loading.value = false
      }
    }
  }

  async function setCity(selected: City, remember: boolean): Promise<void> {
    const revision = ++cityRevision
    city.value = selected
    cache.value = null
    forecastError.value = ''
    storageError.value = ''
    loading.value = true
    if (remember) {
      selectionWrite = selectionWrite.then(async () => {
        try {
          unwrap(await storage.set(selectionKey, selected))
        } catch (error) {
          if (revision === cityRevision) storageError.value = `无法保存所选城市 · ${message(error)}`
        }
      })
    }
    let stored: CachedForecast | null = null
    try {
      stored = unwrap(await storage.get<CachedForecast>(cacheKey(selected)))
    } catch (error) {
      if (revision === cityRevision) storageError.value = `无法读取天气缓存 · ${message(error)}`
    }
    if (revision !== cityRevision) return
    updateClock()
    cache.value = stored
    if (stored && !cacheNeedsRefresh(stored, now.value)) loading.value = false
    else await fetchForecast(selected, revision)
  }

  function selectCity(selected: City): void {
    query.value = ''
    locationRevision++
    locating.value = false
    located.value = false
    locationError.value = ''
    // Search results are reactive. Send a plain record through the SDK's MessagePort.
    void setCity({ ...selected }, true)
  }

  async function restore(): Promise<void> {
    const revision = cityRevision
    try {
      const manual = unwrap(await storage.get<City>(selectionKey))
      const selected = manual ?? unwrap(await storage.get<City>(locationKey))
      if (selected && revision === cityRevision) await setCity(selected, false)
    } catch (error) {
      if (revision === cityRevision) storageError.value = `无法恢复上次所选城市 · ${message(error)}`
    }
  }

  async function locate(): Promise<boolean> {
    if (locating.value) return false
    const revision = cityRevision
    const locationRequest = ++locationRevision
    locating.value = true
    locationError.value = ''
    try {
      const local = unwrap(await worker.call<City>('locate', {}))
      if (revision !== cityRevision) return false
      located.value = true
      void storage.set(locationKey, local)
      await setCity(local, false)
      return true
    } catch (error) {
      if (revision === cityRevision) locationError.value = message(error)
      return false
    } finally {
      if (locationRequest === locationRevision) locating.value = false
    }
  }

  async function open(): Promise<void> {
    const revision = cityRevision
    settingsBusy.value = true
    try {
      settings.value = unwrap(await worker.call<Settings>('settings', {}))
      if (!settings.value.hasPrivateKey) showSettings.value = true
    } catch (error) {
      settingsError.value = message(error)
      showSettings.value = true
    } finally {
      settingsBusy.value = false
    }
    if (settings.value?.hasAmapKey && await locate()) return
    if (revision === cityRevision) await restore()
  }

  async function saveSettings(form: SettingsForm): Promise<void> {
    settingsError.value = ''
    settingsBusy.value = true
    try {
      settings.value = unwrap(await worker.call<Settings>('save-settings', form))
      showSettings.value = false
    } catch (error) {
      settingsError.value = message(error)
      return
    } finally {
      settingsBusy.value = false
    }
    if (settings.value?.hasAmapKey && await locate()) return
    if (city.value) refresh()
    else await restore()
  }

  function refresh(): void {
    if (city.value && !loading.value) void fetchForecast(city.value, cityRevision)
  }

  function resume(): void {
    updateClock()
    if (cache.value && cacheNeedsRefresh(cache.value, now.value)) refresh()
  }

  onScopeDispose(() => {
    clearTimeout(searchTimer)
    searchRevision++
    cityRevision++
    locationRevision++
  })

  return { query, cities, searchStatus, searchError, city, cache, rows, loading, forecastError, storageError,
    settings, settingsError, settingsBusy, showSettings, locating, locationError, located,
    search, selectCity, restore, open, saveSettings, locate, refresh, resume, updateClock }
}
