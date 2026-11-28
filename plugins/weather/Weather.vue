<script setup lang="ts">
import { computed, onMounted, reactive, watch } from 'vue'
import { CloudFog, CloudLightning, CloudRain, CloudSnow, CloudSun, Cloudy, Droplet, LocateFixed, MoonStar, RefreshCw, Search, Settings2, Sun, Thermometer, Wind } from '@lucide/vue'
import { pageActive, useActiveInterval } from '../sdk/page-activity'
import { cacheTime, cityRegion, forecastLength } from './forecast'
import { useWeather, type SettingsForm } from './use-weather'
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
const metrics = computed(() => [
  { label: '体感温度', value: temperature(current.value?.feelsLike), icon: Thermometer },
  { label: '湿度', value: format(current.value?.humidity, '%'), icon: Droplet },
  { label: '云量', value: format(current.value?.cloudCover, '%'), icon: Cloudy },
  { label: '紫外线指数', value: format(current.value?.uvIndex), icon: Sun },
  { label: '风力', value: format(current.value?.wind, '级'), icon: Wind },
])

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
      <form class="weather-search" role="search" @submit.prevent="search">
        <Search :size="17" aria-hidden="true" />
        <input v-model="query" aria-label="搜索城市" placeholder="搜索城市" maxlength="100" autocomplete="off" :disabled="!settings?.hasPrivateKey" />
        <button v-if="query.trim()" type="submit">搜索</button>
      </form>
      <button class="tool-button" type="button" title="高德定位" aria-label="高德定位" :disabled="locating || !settings?.hasAmapKey" @click="locate">
        <LocateFixed :size="18" aria-hidden="true" />
      </button>
      <button class="tool-button" type="button" title="天气设置" aria-label="天气设置" :aria-expanded="showSettings" @click="showSettings = !showSettings">
        <Settings2 :size="18" aria-hidden="true" />
      </button>
    </header>

    <section v-if="showSettings" class="weather-panel configuration" aria-labelledby="weather-settings">
      <h2 id="weather-settings">天气接口设置</h2>
      <p>在和风天气控制台查看接入信息。私钥和高德 Key 保存在本机系统凭据库。</p>
      <form class="configuration-form" autocomplete="off" @submit.prevent="saveSettings({ ...form })">
        <label class="wide">API Host<input v-model="form.host" required maxlength="262" placeholder="你的 API Host" spellcheck="false" /></label>
        <label>开发者 ID<input v-model="form.developerId" required maxlength="64" spellcheck="false" /></label>
        <label>项目 ID<input v-model="form.projectId" required maxlength="64" spellcheck="false" /></label>
        <label>凭据 ID<input v-model="form.credentialId" required maxlength="64" spellcheck="false" /></label>
        <label>高德 Web 服务 Key<input v-model="form.amapKey" type="password" maxlength="64" autocomplete="new-password" :placeholder="settings?.hasAmapKey ? '已设置，留空保留' : '选填，用于 IP 定位'" /></label>
        <label class="wide">Ed25519 私钥<input v-model="form.privateKey" type="password" maxlength="512" autocomplete="new-password" :required="!settings?.hasPrivateKey" :placeholder="settings?.hasPrivateKey ? '已设置，留空保留' : '粘贴完整 PRIVATE KEY PEM'" spellcheck="false" /></label>
        <p v-if="settingsError" class="wide" role="alert">{{ settingsError }}</p>
        <div class="configuration-actions wide">
          <label v-if="settings?.hasAmapKey" class="checkbox"><input v-model="form.clearAmap" type="checkbox" /> 清除高德 Key</label>
          <button type="submit" :disabled="settingsBusy">{{ settingsBusy ? '保存中…' : '保存到本机' }}</button>
        </div>
      </form>
    </section>

    <div v-if="searchStatus !== 'idle'" class="weather-panel weather-search-results">
      <p v-if="searchStatus === 'loading'" role="status">正在搜索城市…</p>
      <p v-else-if="searchStatus === 'error'" role="alert">城市搜索失败 · {{ searchError }}</p>
      <p v-else-if="!cities.length" role="status">未找到匹配的城市</p>
      <ul v-else aria-label="城市搜索结果">
        <li v-for="result in cities" :key="result.id">
          <button type="button" @click="selectCity(result)"><strong>{{ result.name }}</strong><span>{{ cityRegion(result) }}</span></button>
        </li>
      </ul>
    </div>

    <section v-if="city" class="weather-hero" aria-label="当前天气">
      <div class="hero-heading">
        <div>
          <h1>{{ city.name }}</h1>
          <p>{{ cityRegion(city) }}<span v-if="located"> · 高德定位</span></p>
        </div>
        <button class="tool-button" type="button" :disabled="loading || !settings?.hasPrivateKey" @click="refresh">
          <RefreshCw :size="15" :class="{ spin: loading }" aria-hidden="true" />
          {{ loading ? '更新中' : forecastError ? '重试' : '刷新' }}
        </button>
      </div>
      <div class="hero-reading">
        <div>
          <p class="hero-temperature">{{ temperature(current?.temperature, 1) }}</p>
          <p class="hero-condition">{{ current?.condition ?? '—' }}</p>
        </div>
        <component :is="symbol(current?.icon)" :size="84" class="hero-icon" aria-hidden="true" />
      </div>
      <p v-if="current?.time" class="weather-updated">{{ current.time.slice(0, 16).replace('T', ' ') }} 当地实况</p>
    </section>

    <p v-if="locating" class="weather-status" role="status">正在通过高德定位城市…</p>
    <p v-if="locationError" class="weather-status" role="status">{{ locationError }}<span v-if="city"> · 当前显示 {{ city.name }}</span></p>
    <p v-if="loading && !current" class="weather-status" role="status">正在加载天气…</p>
    <p v-if="forecastError" class="weather-status weather-warning" role="alert">
      <template v-if="cache">离线缓存 · {{ cacheTime(cache) }}（当地时间）<br /></template>
      {{ forecastError }}
    </p>
    <p v-if="storageError" class="weather-status" role="alert">{{ storageError }}</p>

    <template v-if="weather">
      <section class="weather-panel hourly" aria-labelledby="hourly-title">
        <h2 id="hourly-title">逐小时预报</h2>
        <p v-if="weather.hourlyUnavailable || !weather.hours.length" class="panel-note">暂无小时预报</p>
        <ul v-else class="hourly-track" tabindex="0" aria-label="逐小时预报，可横向滚动">
          <li v-for="hour in weather.hours" :key="hour.time">
            <time :datetime="hour.time">{{ hour.time.slice(11, 16) }}</time>
            <component :is="symbol(hour.icon)" :size="24" :aria-label="hour.condition ?? undefined" />
            <strong>{{ temperature(hour.temperature) }}</strong>
            <small v-if="hour.rainProbability != null"><Droplet :size="11" aria-hidden="true" />{{ hour.rainProbability }}%</small>
          </li>
        </ul>
      </section>
      <section class="weather-panel daily" aria-labelledby="daily-title">
        <div class="panel-heading"><h2 id="daily-title">10 天预报</h2><span>最高 / 最低温（°C）</span></div>
        <p v-if="rows.length < forecastLength" class="panel-note" role="status">有 {{ forecastLength - rows.length }} 天的数据暂缺。</p>
        <div v-if="rows.length" class="daily-scroll" tabindex="0" aria-label="十天预报，可横向滚动">
          <div class="daily-track" :style="{ '--days': rows.length }">
            <div class="daily-dates">
              <div v-for="day in rows" :key="day.date" :class="{ today: day.today }">
                <span>{{ day.today ? '今天' : day.weekday }}</span>
                <time :datetime="day.date" :aria-current="day.today ? 'date' : undefined">{{ day.date.slice(5).replace('-', '/') }}</time>
                <component :is="symbol(day.icon)" :size="25" aria-hidden="true" />
                <span>{{ day.condition ?? '—' }}</span>
              </div>
            </div>
            <TemperatureTrend :rows="rows" />
            <div class="daily-rain" aria-label="每日最大降水概率">
              <div v-for="day in rows" :key="day.date" :title="day.trend ? '趋势参考' : undefined">
                <span><Droplet :size="12" aria-hidden="true" />{{ format(day.rainProbability, '%') }}</span>
                <small v-if="day.trend">趋势参考</small>
              </div>
            </div>
          </div>
        </div>
      </section>
      <section class="weather-panel weather-metrics" aria-labelledby="metrics-title">
        <h2 id="metrics-title">天气详情</h2>
        <dl><div v-for="metric in metrics" :key="metric.label"><dt><component :is="metric.icon" :size="19" aria-hidden="true" />{{ metric.label }}</dt><dd>{{ metric.value }}</dd></div></dl>
      </section>
    </template>
    <p v-else-if="!city && !showSettings && !settingsBusy && !locating && searchStatus === 'idle'" class="weather-status">搜索城市或使用高德定位查看天气。</p>
    <footer>天气数据 和风天气<span v-if="settings?.hasAmapKey"> · 城市定位 高德地图</span></footer>
  </main>
</template>

<style src="./weather.css"></style>
