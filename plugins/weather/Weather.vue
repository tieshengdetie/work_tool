<script setup lang="ts">
import { submitInSandbox } from '../sdk/submit'
import { computed, onMounted, reactive, watch } from 'vue'
import { CloudMoon, CloudFog, CloudLightning, CloudRain, CloudSnow, CloudSun, Cloudy, Droplet, LocateFixed, MoonStar, RefreshCw, Search, Settings2, Sun } from '@lucide/vue'
import { pageActive, useActiveInterval } from '../sdk/page-activity'
import { cacheTime, cityRegion, forecastLength } from './forecast'
import { useWeather, type SettingsForm } from './use-weather'
import WeatherMetrics from './WeatherMetrics.vue'
import UiSwitch from '../sdk/components/UiSwitch.vue'
import TemperatureTrend from './TemperatureTrend.vue'

defineOptions({ inheritAttrs: false })

const { query, cities, searchStatus, searchError, city, cache, rows, loading, forecastError, storageError,
  settings, settingsError, settingsBusy, showSettings, locating, locationError, located,
  search, selectCity, open, saveSettings, locate, refresh, resume, updateClock } = useWeather()

const form = reactive<SettingsForm>({
  host: '', developerId: '', projectId: '', credentialId: '', privateKey: '', amapKey: '', clearAmap: false,
})
const weather = computed(() => cache.value?.forecast)
const current = computed(() => weather.value?.current)
const today = computed(() => rows.value.find(day => day.today))
function sky(icon: string | null | undefined) {
  if (icon === '100') return 'sky-clear'
  if (icon && ['150', '151', '152', '153', '350', '351', '456', '457'].includes(icon)) return 'sky-night'
  if (icon?.startsWith('3') || icon?.startsWith('4')) return 'sky-rain'
  return 'sky-cloudy'
}

watch([showSettings, settings], ([show, saved]) => {
  form.privateKey = ''
  form.amapKey = ''
  form.clearAmap = false
  if (show && saved) {
    const { host, developerId, projectId, credentialId } = saved
    Object.assign(form, { host, developerId, projectId, credentialId })
  }
})

function format(value: number | string | null | undefined, suffix = ''): string {
  return value == null ? '—' : `${value}${suffix}`
}
function temperature(value: number | null | undefined, digits = 0): string {
  return format(value == null ? null : Number(value.toFixed(digits)), '°')
}
function symbol(code: string | null | undefined) {
  if (code === '100') return Sun
  if (code === '150') return MoonStar
  if (code?.startsWith('15')) return CloudMoon
  if (code === '104') return Cloudy
  if (code === '302' || code === '303' || code === '304') return CloudLightning
  if (code?.startsWith('3')) return CloudRain
  if (code?.startsWith('4')) return CloudSnow
  if (code?.startsWith('5')) return CloudFog
  return CloudSun
}

onMounted(open)
watch(pageActive, active => { if (active) resume() })
useActiveInterval(updateClock, 30_000)
</script>

<template>
  <main class="plugin-page weather-page" aria-label="天气">
    <header class="weather-toolbar">
      <form class="search-box weather-search" role="search" @submit.prevent="search">
        <Search :size="17" aria-hidden="true" />
        <input v-model="query" aria-label="搜索城市" placeholder="搜索城市" maxlength="100" autocomplete="off" :disabled="!settings?.hasPrivateKey" />
        <button v-if="query.trim()" class="text-button" type="submit" @click="submitInSandbox">搜索</button>
      </form>
      <button class="icon-button secondary" type="button" title="高德定位" aria-label="高德定位" :disabled="locating || !settings?.hasAmapKey" @click="locate">
        <LocateFixed :size="18" aria-hidden="true" />
      </button>
      <button class="icon-button secondary" type="button" title="天气设置" aria-label="天气设置" :aria-expanded="showSettings" @click="showSettings = !showSettings">
        <Settings2 :size="18" aria-hidden="true" />
      </button>
    </header>

    <section v-if="showSettings" class="card card-pad weather-panel configuration" aria-labelledby="weather-settings">
      <h2 id="weather-settings">天气接口设置</h2>
      <p>私钥和高德 Key 保存在本机系统凭据库。</p>
      <form class="form-grid configuration-form" autocomplete="off" @submit.prevent="saveSettings({ ...form })">
        <label class="field full">API Host<input v-model="form.host" required maxlength="262" placeholder="你的 API Host" spellcheck="false" /></label>
        <label class="field">开发者 ID<input v-model="form.developerId" required maxlength="64" spellcheck="false" /></label>
        <label class="field">项目 ID<input v-model="form.projectId" required maxlength="64" spellcheck="false" /></label>
        <label class="field">凭据 ID<input v-model="form.credentialId" required maxlength="64" spellcheck="false" /></label>
        <label class="field">高德 Web 服务 Key<input v-model="form.amapKey" type="password" maxlength="64" autocomplete="new-password" :placeholder="settings?.hasAmapKey ? '已设置，留空保留' : '选填，用于 IP 定位'" /></label>
        <label class="field full">Ed25519 私钥<input v-model="form.privateKey" type="password" maxlength="512" autocomplete="new-password" :required="!settings?.hasPrivateKey" :placeholder="settings?.hasPrivateKey ? '已设置，留空保留' : '粘贴完整 PRIVATE KEY PEM'" spellcheck="false" /></label>
        <p v-if="settingsError" class="wide" role="alert">{{ settingsError }}</p>
        <div class="configuration-actions wide">
          <label v-if="settings?.hasAmapKey" class="checkbox"><UiSwitch v-model="form.clearAmap" /> 清除高德 Key</label>
          <button type="submit" @click="submitInSandbox" class="button primary" :disabled="settingsBusy">{{ settingsBusy ? '保存中…' : '保存到本机' }}</button>
        </div>
      </form>
    </section>

    <div v-if="searchStatus !== 'idle'" class="card card-pad weather-panel weather-search-results">
      <p v-if="searchStatus === 'loading'" role="status">正在搜索城市…</p>
      <p v-else-if="searchStatus === 'error'" role="alert">城市搜索失败 · {{ searchError }}</p>
      <p v-else-if="!cities.length" role="status">未找到匹配的城市</p>
      <ul v-else aria-label="城市搜索结果">
        <li v-for="result in cities" :key="result.id">
          <button type="button" @click="selectCity(result)"><strong>{{ result.name }}</strong><span>{{ cityRegion(result) }}</span></button>
        </li>
      </ul>
    </div>

    <section v-if="city" class="weather-hero" :class="sky(current?.icon)" aria-label="当前天气">
      <div class="weather-orb-glow" aria-hidden="true" />
      <div class="hero-heading">
        <div class="hero-location">
          <h1>{{ city.name }}</h1>
          <span class="weather-glass-chip"><LocateFixed v-if="located" :size="13" />{{ cityRegion(city) }}<span v-if="located"> · 高德定位</span></span>
          <span v-if="current?.time" class="weather-updated">实况更新 {{ current.time.slice(0, 16).replace('T', ' ') }}</span>
        </div>
        <button class="weather-glass-chip" type="button" :disabled="loading || !settings?.hasPrivateKey" @click="refresh">
          <RefreshCw :size="15" :class="{ spin: loading }" aria-hidden="true" />
          {{ loading ? '更新中' : forecastError ? '重试' : '刷新' }}
        </button>
      </div>
      <div class="hero-reading">
        <div class="hero-current">
          <component :is="symbol(current?.icon)" :size="64" aria-hidden="true" />
          <strong>{{ current?.temperature == null ? '—' : Number(current.temperature.toFixed(1)) }}<small>°C</small></strong>
          <span>{{ current?.condition ?? '—' }}</span>
        </div>
        <div class="weather-range-box">
          <div class="weather-range-item"><span>今日最高温</span><strong>{{ format(today?.maximum, '°C') }}</strong></div>
          <div class="weather-range-item"><span>今日最低温</span><strong>{{ format(today?.minimum, '°C') }}</strong></div>
        </div>
      </div>
    </section>
    <WeatherMetrics v-if="current" :current="current" />

    <p v-if="locating" class="weather-status" role="status">正在通过高德定位城市…</p>
    <p v-if="locationError" class="weather-status" role="status">{{ locationError }}<span v-if="city"> · 当前显示 {{ city.name }}</span></p>
    <p v-if="loading && !current" class="weather-status" role="status">正在加载天气…</p>
    <p v-if="forecastError" class="weather-status weather-warning" role="alert">
      <template v-if="cache">离线缓存 · {{ cacheTime(cache) }}（当地时间）<br /></template>
      {{ forecastError }}
    </p>
    <p v-if="storageError" class="weather-status" role="alert">{{ storageError }}</p>

    <template v-if="weather">
      <section class="card card-pad weather-panel hourly" aria-labelledby="hourly-title">
        <div class="panel-heading"><h2 id="hourly-title">逐小时预报</h2><div class="w-legend"><span class="w-legend-item"><i class="w-dot maximum" />气温 °C</span><span class="w-legend-item"><Droplet :size="13" />降水概率 %</span></div></div>
        <p v-if="weather.hourlyUnavailable || !weather.hours.length" class="panel-note">暂无小时预报</p>
        <ul v-else class="hourly-track" tabindex="0" aria-label="逐小时预报，可横向滚动">
          <li v-for="hour in weather.hours" :key="hour.time">
            <time :datetime="hour.time">{{ hour.time.slice(11, 16) }}</time>
            <component :is="symbol(hour.icon)" class="weather-symbol" :class="sky(hour.icon)" :size="24" :aria-label="hour.condition ?? undefined" />
            <span>{{ hour.condition ?? '—' }}</span>
            <strong>{{ temperature(hour.temperature) }}</strong>
            <small class="rain-pill"><Droplet :size="11" aria-hidden="true" />{{ format(hour.rainProbability, '%') }}</small>
          </li>
        </ul>
      </section>
      <section class="card card-pad weather-panel daily" aria-labelledby="daily-title">
        <div class="panel-heading"><h2 id="daily-title">10 天预报</h2><div class="w-legend"><span class="w-legend-item"><i class="w-dot maximum" />最高温 °C</span><span class="w-legend-item"><i class="w-dot minimum" />最低温 °C</span><span class="w-legend-item"><Droplet :size="13" />降水概率 %</span></div></div>
        <p v-if="rows.length < forecastLength" class="panel-note" role="status">有 {{ forecastLength - rows.length }} 天的数据暂缺。</p>
        <div v-if="rows.length" class="daily-scroll" tabindex="0" aria-label="十天预报，可横向滚动">
          <div class="daily-track" :style="{ '--days': rows.length }">
            <div class="daily-row">
              <div class="daily-row-label"><span>日期 / 天气</span></div>
              <div class="daily-dates">
                <div v-for="day in rows" :key="day.date" :class="{ today: day.today }">
                  <span>{{ day.today ? '今天' : day.weekday }}</span>
                  <time :datetime="day.date" :aria-current="day.today ? 'date' : undefined">{{ day.date.slice(5).replace('-', '/') }}</time>
                  <component :is="symbol(day.icon)" class="weather-symbol" :class="sky(day.icon)" :size="25" aria-hidden="true" />
                  <span>{{ day.condition ?? '—' }}</span>
                </div>
              </div>
            </div>
            <div class="daily-row">
              <div class="daily-row-label"><span class="maximum">最高温</span><span class="minimum">最低温</span></div>
              <TemperatureTrend :rows="rows" />
            </div>
            <div class="daily-row daily-rain-row">
              <div class="daily-row-label"><span>降水概率</span></div>
              <div class="daily-rain" aria-label="每日最大降水概率">
                <div v-for="day in rows" :key="day.date" :title="day.trend ? '趋势参考' : undefined">
                  <span class="rain-pill"><Droplet :size="12" aria-hidden="true" />{{ format(day.rainProbability, '%') }}</span>
                  <small v-if="day.trend">趋势参考</small>
                </div>
              </div>
            </div>
          </div>
        </div>
      </section>
    </template>
    <p v-else-if="!city && !showSettings && !settingsBusy && !locating && searchStatus === 'idle'" class="weather-status">搜索城市或使用高德定位查看天气。</p>
    <footer>天气数据 和风天气<span v-if="settings?.hasAmapKey"> · 城市定位 高德地图</span></footer>
  </main>
</template>

<style src="./weather.css"></style>
