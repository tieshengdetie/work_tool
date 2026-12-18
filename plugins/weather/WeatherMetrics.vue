<script setup lang="ts">
import { computed } from 'vue'
import { CloudSun, Droplet, Sun, Thermometer, Wind } from '@lucide/vue'
import type { Forecast } from './forecast'

const props = defineProps<{ current: Forecast['current'] }>()

// These ranges describe the position on the scale. Keep the original reading even outside the scale.
function scale(value: number | null, min: number, max: number, levels: [number, string][]) {
  if (value == null) return { position: null, level: '暂无' }
  const position = Math.min(100, Math.max(0, (value - min) / (max - min) * 100))
  return { position, level: levels.find(([until]) => value < until)?.[1] ?? levels[levels.length - 1][1] }
}
const metrics = computed(() => {
  const { feelsLike, humidity, uvIndex, wind, cloudCover } = props.current
  const windRange = wind?.match(/\d+/g)
  const windLevel = windRange ? Number(windRange.at(-1)) : null
  return [
    { key: 'feels', label: '体感温度', icon: Thermometer, value: feelsLike, unit: '°C', ticks: ['冷 -10°', '舒适', '热 35°'],
      ...scale(feelsLike, -10, 35, [[5, '寒冷'], [16, '偏凉'], [26, '舒适'], [32, '偏热'], [Infinity, '炎热']]) },
    { key: 'humidity', label: '相对湿度', icon: Droplet, value: humidity, unit: '%', ticks: ['0% 干', '50% 适', '100% 湿'],
      ...scale(humidity, 0, 100, [[40, '干燥'], [61, '适宜'], [Infinity, '潮湿']]) },
    { key: 'uv', label: '紫外线指数', icon: Sun, value: uvIndex, unit: '级', ticks: ['0 弱', '3 中', '6 强', '11+'],
      ...scale(uvIndex, 0, 11, [[3, '弱'], [6, '中等'], [8, '强'], [11, '很强'], [Infinity, '极强']]) },
    { key: 'wind', label: '风力', icon: Wind, value: wind, unit: '级', ticks: ['1级', '3级', '6级+'],
      ...scale(windLevel, 0, 6, [[1, '无风'], [3, '轻风'], [4, '微风'], [6, '和缓'], [8, '强风'], [Infinity, '大风']]) },
    { key: 'cloud', label: '云量', icon: CloudSun, value: cloudCover, unit: '%', ticks: ['0% 晴', '50%', '100% 阴'],
      ...scale(cloudCover, 0, 100, [[10, '晴朗'], [30, '少云'], [80, '多云'], [Infinity, '阴']]) },
  ]
})
</script>

<template>
  <section class="weather-metrics" aria-labelledby="metrics-title">
    <h2 id="metrics-title" class="weather-sr">实时气象指标</h2>
    <dl class="metrics-bento">
      <div v-for="metric in metrics" :key="metric.key" class="metric-tile" :class="metric.key">
        <dt class="metric-head">
          <span class="metric-name"><span class="metric-ico"><component :is="metric.icon" :size="15" aria-hidden="true" /></span>{{ metric.label }}</span>
          <span class="badge">{{ metric.level }}</span>
        </dt>
        <dd class="metric-val">{{ metric.value ?? '—' }}<small>{{ metric.unit }}</small></dd>
        <dd aria-hidden="true">
          <div v-if="metric.key === 'wind'" class="wind-bars">
            <i v-for="n in 6" :key="n" :style="{ height: 4 + n * 2 + 'px' }" :class="{ on: n / 6 * 100 <= (metric.position ?? 0) }" />
          </div>
          <div v-else class="metric-bar" :class="{ missing: metric.position == null }">
            <template v-if="metric.position != null">
              <i v-if="metric.key === 'feels' || metric.key === 'uv'" class="metric-bar-dot" :style="{ left: metric.position + '%' }" />
              <i v-else class="metric-fill" :style="{ width: metric.position + '%' }" />
            </template>
          </div>
          <div class="metric-scale"><span v-for="tick in metric.ticks" :key="tick">{{ tick }}</span></div>
        </dd>
      </div>
    </dl>
  </section>
</template>
