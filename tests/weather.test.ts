import { effectScope, reactive } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Result } from '../src/shared/types'
import { cacheNeedsRefresh, cityRegion, forecastDays, windScale, type CachedForecast, type City } from '../plugins/weather/forecast'
import { useWeather } from '../plugins/weather/use-weather'

const sdk = vi.hoisted(() => ({ get: vi.fn(), set: vi.fn(), call: vi.fn() }))
vi.mock('../plugins/sdk', () => ({
  storage: { get: sdk.get, set: sdk.set }, worker: { call: sdk.call },
  unwrap: <T>(result: Result<T>) => { if (!result.ok) throw new Error(result.error); return result.data },
}))

const guangzhou: City = { id: 1809858, name: '广州', latitude: 23.11667, longitude: 113.25,
  admin1: '广东', admin2: '广州市', admin3: null, admin4: null, country: '中国' }
const springfield: City = { id: 4250542, name: 'Springfield', latitude: 39.80, longitude: -89.64,
  admin1: '伊利诺伊州', admin2: '桑加蒙县', admin3: null, admin4: null, country: '美国' }
const ok = <T>(data: T): Result<T> => ({ ok: true, data })
const at = (date: string) => Date.parse(date)
const beforeMidnight = at('2026-11-28T15:58:00Z')
const afterMidnight = at('2026-11-28T16:01:00Z')

function cached(timezone = 'Asia/Shanghai', localDate = '2026-11-28'): CachedForecast {
  return { savedAt: beforeMidnight, forecast: {
    timezone, utcOffsetSeconds: 28_800, localDate,
    current: { time: `${localDate}T23:45`, temperature: 21, condition: '多云', icon: '101',
      feelsLike: 21, humidity: 60, cloudCover: null, uvIndex: 1, wind: '2' },
    hours: [], hourlyUnavailable: false,
    days: Array.from({ length: 10 }, (_, index) => ({
      date: new Date(at(`${localDate}T00:00:00Z`) + index * 86_400_000).toISOString().slice(0, 10),
      condition: '多云', icon: '101', minimum: 15, maximum: 23, rainProbability: 0,
    })).reverse(),
  } }
}

it('handles numeric wind scales and uses the upper end of text ranges for the bars', () => {
  expect(windScale(2)).toBe(2)
  expect(windScale(0)).toBe(0)
  expect(windScale('2')).toBe(2)
  expect(windScale('2-3')).toBe(3)
  expect(windScale(null)).toBeNull()
  expect(windScale('')).toBeNull()
})

describe('weather forecast dates', () => {
  it('orders 10 days including today and marks days eight through ten as trends', () => {
    const rows = forecastDays(cached(), beforeMidnight)
    expect(rows).toHaveLength(10)
    expect(rows[0]).toMatchObject({ date: '2026-11-28', weekday: '周六', today: true, trend: false })
    expect(rows.at(-1)).toMatchObject({ date: '2026-12-07', today: false, trend: true })
    expect(rows.filter(day => day.trend)).toHaveLength(3)
  })

  it('uses the city date at midnight even when cache is less than 30 minutes old', () => {
    const shanghai = cached()
    const chicago = cached('America/Chicago')
    expect(forecastDays(shanghai, afterMidnight)).toHaveLength(9)
    expect(forecastDays(shanghai, afterMidnight)[0]).toMatchObject({ date: '2026-11-29', today: true })
    expect(forecastDays(chicago, afterMidnight)[0]).toMatchObject({ date: '2026-11-28', today: true })
    expect(cacheNeedsRefresh(shanghai, afterMidnight)).toBe(true)
    expect(cacheNeedsRefresh(chicago, afterMidnight)).toBe(false)
    expect(cacheNeedsRefresh(chicago, beforeMidnight + 30 * 60_000 + 1)).toBe(true)
  })

  it('retains only returned dates and distinguishes similarly named locations', () => {
    const cache = cached()
    cache.forecast.days = cache.forecast.days.filter(day => day.date !== '2026-12-01')
    expect(forecastDays(cache, beforeMidnight)).toHaveLength(9)
    expect(cityRegion(springfield)).toContain('伊利诺伊州')
    expect(cityRegion({ ...springfield, admin1: '密苏里州' })).toContain('密苏里州')
  })
})

describe('weather requests and cache', () => {
  let scope: ReturnType<typeof effectScope>
  let weather: ReturnType<typeof useWeather>

  beforeEach(() => {
    vi.resetAllMocks()
    vi.useFakeTimers()
    vi.setSystemTime(beforeMidnight)
    sdk.get.mockResolvedValue(ok(null))
    sdk.set.mockResolvedValue(ok(null))
    scope = effectScope()
    weather = scope.run(useWeather)!
  })

  afterEach(() => { scope.stop(); vi.useRealTimers() })

  it('ignores earlier searches and exposes no results and failures separately', async () => {
    let resolveFirst!: (result: Result<City[]>) => void
    sdk.call.mockReturnValueOnce(new Promise(resolve => { resolveFirst = resolve }))
      .mockResolvedValueOnce(ok([])).mockResolvedValueOnce({ ok: false, error: '无法连接' })
    weather.query.value = '广州'
    await vi.advanceTimersByTimeAsync(250)
    expect(sdk.call).toHaveBeenCalledWith('search', { name: '广州' })
    weather.query.value = '不存在的地点'
    await weather.search()
    resolveFirst(ok([guangzhou]))
    await vi.advanceTimersByTimeAsync(0)
    expect(weather.searchStatus.value).toBe('done')
    expect(weather.cities.value).toEqual([])
    await weather.search()
    expect(weather.searchStatus.value).toBe('error')
  })

  it('keeps the last city and its own forecast when an old response arrives late', async () => {
    let resolveFirst!: (result: Result<CachedForecast['forecast']>) => void
    sdk.call.mockReturnValueOnce(new Promise(resolve => { resolveFirst = resolve }))
      .mockResolvedValueOnce(ok(cached('America/Chicago').forecast))
    weather.selectCity(guangzhou)
    await vi.advanceTimersByTimeAsync(0)
    weather.selectCity(reactive(springfield))
    await vi.advanceTimersByTimeAsync(0)
    resolveFirst(ok(cached().forecast))
    await vi.advanceTimersByTimeAsync(0)
    expect(weather.city.value).toEqual(springfield)
    expect(weather.cache.value?.forecast.timezone).toBe('America/Chicago')
    expect(sdk.set).not.toHaveBeenCalledWith('qweather.1809858', expect.anything())
    const selection = sdk.set.mock.calls.filter(([key]) => key === 'selected-city').at(-1)?.[1]
    expect(structuredClone(selection)).toEqual(springfield)
  })

  it('restores the city, keeps its stale cache offline, and updates it on retry', async () => {
    vi.setSystemTime(afterMidnight)
    sdk.get.mockResolvedValueOnce(ok(guangzhou)).mockResolvedValueOnce(ok(cached()))
    sdk.call.mockResolvedValueOnce({ ok: false, error: '无法连接 Open-Meteo' })
      .mockResolvedValueOnce(ok(cached('Asia/Shanghai', '2026-11-29').forecast))
    await weather.restore()
    expect(weather.city.value).toEqual(guangzhou)
    expect(weather.forecastError.value).toBe('无法连接 Open-Meteo')
    expect(weather.cache.value?.savedAt).toBe(beforeMidnight)
    expect(weather.rows.value).toHaveLength(9)
    expect(weather.rows.value[0]).toMatchObject({ date: '2026-11-29', today: true })
    expect(sdk.set).not.toHaveBeenCalled()
    weather.refresh()
    await vi.advanceTimersByTimeAsync(0)
    expect(weather.forecastError.value).toBe('')
    expect(weather.rows.value).toHaveLength(10)
    expect(sdk.set).toHaveBeenCalledWith('qweather.1809858', expect.objectContaining({ savedAt: afterMidnight }))
  })

  it('opens a fresh saved forecast without requesting it again', async () => {
    sdk.get.mockResolvedValueOnce(ok(guangzhou)).mockResolvedValueOnce(ok(cached()))
    await weather.restore()
    expect(weather.rows.value).toHaveLength(10)
    expect(sdk.call).not.toHaveBeenCalled()
    expect(weather.loading.value).toBe(false)

    vi.setSystemTime(afterMidnight)
    sdk.call.mockResolvedValueOnce(ok(cached('Asia/Shanghai', '2026-11-29').forecast))
    weather.resume()
    await vi.advanceTimersByTimeAsync(0)
    expect(sdk.call).toHaveBeenCalledOnce()
    expect(weather.rows.value[0]).toMatchObject({ date: '2026-11-29', today: true })
  })

  it('uses the located city on open without replacing the stored manual city', async () => {
    sdk.call.mockResolvedValueOnce(ok({ hasPrivateKey: true, hasAmapKey: true }))
      .mockResolvedValueOnce(ok(guangzhou)).mockResolvedValueOnce(ok(cached().forecast))
    await weather.open()
    expect(weather.located.value).toBe(true)
    expect(weather.city.value).toEqual(guangzhou)
    expect(sdk.set).not.toHaveBeenCalledWith('selected-city', expect.anything())
    expect(sdk.call).toHaveBeenCalledWith('forecast', guangzhou)
  })

  it('restores the manual city when Amap location is unavailable', async () => {
    sdk.call.mockResolvedValueOnce(ok({ hasPrivateKey: true, hasAmapKey: true }))
      .mockResolvedValueOnce({ ok: false, error: '定位失败' })
    sdk.get.mockResolvedValueOnce(ok(guangzhou)).mockResolvedValueOnce(ok(cached()))
    await weather.open()
    expect(weather.city.value).toEqual(guangzhou)
    expect(weather.locationError.value).toBe('定位失败')
    expect(weather.rows.value).toHaveLength(10)
  })

  it('can show the last located city and its cache when the device is offline', async () => {
    sdk.call.mockResolvedValueOnce(ok({ hasPrivateKey: true, hasAmapKey: true }))
      .mockResolvedValueOnce({ ok: false, error: '无法连接高德地图' })
    sdk.get.mockResolvedValueOnce(ok(null)).mockResolvedValueOnce(ok(guangzhou)).mockResolvedValueOnce(ok(cached()))
    await weather.open()
    expect(weather.city.value).toEqual(guangzhou)
    expect(weather.rows.value).toHaveLength(10)
    expect(sdk.call).not.toHaveBeenCalledWith('forecast', expect.anything())
  })
})
