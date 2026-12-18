<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{ rows: { date: string; maximum: number | null; minimum: number | null }[] }>()
const series = ['maximum', 'minimum'] as const
const height = 116
const chart = computed(() => {
  const values = props.rows.flatMap(day => [day.maximum, day.minimum]).filter(value => value != null)
  const min = values.length ? Math.min(...values) : 0
  const max = values.length ? Math.max(...values) : 0
  function y(value: number | null) {
    if (value == null) return null
    return max === min ? height / 2 : 24 + (max - value) / (max - min) * (height - 48)
  }
  // The SVG's x axis is in percent, matching the centres of the equal-width day cells.
  const points = props.rows.map((row, i) => ({
    x: (i + 0.5) * 100 / props.rows.length, maximum: y(row.maximum), minimum: y(row.minimum), row,
  }))
  const paths = { maximum: '', minimum: '', band: '' }
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1], b = points[i], mid = (a.x + b.x) / 2
    function curve(from: number, to: number, x: number) {
      return `C${mid} ${from} ${mid} ${to} ${x} ${to}`
    }
    // Each segment is independent so that missing readings leave gaps in both lines and fill.
    for (const field of series) {
      const start = a[field], end = b[field]
      if (start != null && end != null) paths[field] += `M${a.x} ${start}` + curve(start, end, b.x)
    }
    if (a.maximum != null && b.maximum != null && a.minimum != null && b.minimum != null) {
      paths.band += `M${a.x} ${a.maximum}` + curve(a.maximum, b.maximum, b.x)
        + `L${b.x} ${b.minimum}` + curve(b.minimum, a.minimum, a.x) + 'Z'
    }
  }
  return { points, paths }
})
</script>

<template>
  <div class="temperature-trend" :style="{ height: height + 'px' }">
    <svg :viewBox="`0 0 100 ${height}`" preserveAspectRatio="none" aria-hidden="true">
      <defs>
        <linearGradient id="temperature-band" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="#f97316" stop-opacity=".22" />
          <stop offset="1" stop-color="#0ea5e9" stop-opacity=".06" />
        </linearGradient>
      </defs>
      <path :d="chart.paths.band" fill="url(#temperature-band)" />
      <path v-for="field in series" :key="field" :class="field" :d="chart.paths[field]" fill="none" stroke="currentColor"
        stroke-width="2.4" vector-effect="non-scaling-stroke" stroke-linecap="round" />
    </svg>
    <template v-for="point in chart.points" :key="point.row.date">
      <template v-for="field in series" :key="field">
        <span v-if="point[field] != null" class="trend-dot" :class="field" aria-hidden="true"
          :style="{ left: point.x + '%', top: point[field] + 'px' }" />
        <span class="trend-value" :class="field" :style="{ left: point.x + '%', top: (point[field] ?? (field === 'maximum' ? 24 : height - 24)) + 'px' }">
          <span class="weather-sr">{{ field === 'maximum' ? '最高温' : '最低温' }}</span>{{ point.row[field] == null ? '—' : Math.round(point.row[field]) + '°' }}
        </span>
      </template>
    </template>
  </div>
</template>
