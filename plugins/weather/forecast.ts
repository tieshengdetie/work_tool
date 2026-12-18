export interface City {
  id: number | string
  name: string
  latitude: number
  longitude: number
  admin1: string | null
  admin2: string | null
  admin3: string | null
  admin4: string | null
  country: string | null
  timezone?: string | null
}

interface ForecastDay {
  date: string
  condition: string | null
  icon: string | null
  minimum: number | null
  maximum: number | null
  rainProbability: number | null
}

export interface Forecast {
  timezone: string | null
  utcOffsetSeconds: number
  localDate: string
  current: {
    time: string | null; temperature: number | null; condition: string | null; icon: string | null
    feelsLike: number | null; humidity: number | null; cloudCover: number | null; uvIndex: number | null; wind: number | string | null
  }
  days: ForecastDay[]
  hours: { time: string; temperature: number | null; condition: string | null; icon: string | null; rainProbability: number | null }[]
  hourlyUnavailable: boolean
}

export interface CachedForecast {
  savedAt: number
  forecast: Forecast
}

export const forecastLength = 10
const dayMs = 86_400_000
const cacheLifetime = 30 * 60_000
const dateParts = { year: 'numeric', month: '2-digit', day: '2-digit' } as const
const weekdayFormatter = new Intl.DateTimeFormat('zh-CN', { weekday: 'short', timeZone: 'UTC' })

export function windScale(value: Forecast['current']['wind']): number | null {
  // Use the upper end of a range for the bars, keeping the original reading for display.
  const parsed = typeof value === 'string' ? Number(value.match(/\d+(?:\.\d+)?/g)?.at(-1)) : value
  return Number.isFinite(parsed) ? parsed : null
}

export function cityRegion(city: City): string {
  const region = [city.admin1, city.admin2, city.admin3, city.admin4, city.country]
    .filter(part => part && part !== city.name)
  return [...new Set(region)].join(' · ') || '—'
}

function formatCityTime(forecast: Forecast, at: number, options: Intl.DateTimeFormatOptions): Intl.DateTimeFormatPart[] {
  if (forecast.timezone) {
    try { return new Intl.DateTimeFormat('zh-CN', { ...options, timeZone: forecast.timezone }).formatToParts(at) }
    catch { /* Fall back to the API's local offset when the OS lacks a time zone. */ }
  }
  return new Intl.DateTimeFormat('zh-CN', { ...options, timeZone: 'UTC' })
    .formatToParts(at + forecast.utcOffsetSeconds * 1000)
}

function cityDate(forecast: Forecast, at: number): string {
  const parts = formatCityTime(forecast, at, dateParts)
  return ['year', 'month', 'day'].map(type => parts.find(part => part.type === type)?.value).join('-')
}

export function cacheTime({ forecast, savedAt }: CachedForecast): string {
  return formatCityTime(forecast, savedAt, { ...dateParts, hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
    .map(part => part.value).join('')
}

export function cacheNeedsRefresh({ forecast, savedAt }: CachedForecast, now: number): boolean {
  return now - savedAt > cacheLifetime || cityDate(forecast, now) !== forecast.localDate
}

export function forecastDays({ forecast, savedAt }: CachedForecast, now: number) {
  const localToday = cityDate(forecast, now)
  const today = localToday === cityDate(forecast, savedAt) ? forecast.localDate : localToday
  const start = Date.parse(`${today}T00:00:00Z`)
  if (!Number.isFinite(start)) return []
  const byDate = new Map(forecast.days.map(day => [day.date, day]))
  const rows = []
  // Add calendar days in UTC after resolving the city's date. DST does not affect this sequence.
  for (let index = 0; index < forecastLength; index++) {
    const date = new Date(start + index * dayMs)
    const row = byDate.get(date.toISOString().slice(0, 10))
    if (row) rows.push({ ...row, weekday: weekdayFormatter.format(date), today: index === 0, trend: index >= 7 })
  }
  return rows
}
