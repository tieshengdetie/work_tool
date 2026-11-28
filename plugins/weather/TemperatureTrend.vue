<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'

const props = defineProps<{ rows: { date: string; maximum: number | null; minimum: number | null }[] }>()
const canvas = ref<HTMLCanvasElement>()
const chartHeight = 104
const numbers = computed(() => props.rows.flatMap(day => [day.maximum, day.minimum]).filter(value => value != null))
const min = computed(() => Math.min(...numbers.value))
const spread = computed(() => Math.max(1, Math.max(...numbers.value) - min.value))
const y = (value: number): number => 24 + (1 - (value - min.value) / spread.value) * (chartHeight - 48)
function draw(): void {
  const el = canvas.value
  if (!el) return
  const width = el.clientWidth
  const density = window.devicePixelRatio || 1
  el.width = width * density
  el.height = chartHeight * density
  const ctx = el.getContext('2d')
  if (!ctx || !width) return
  ctx.scale(density, density)
  const step = width / props.rows.length
  for (const [field, color] of [['maximum', '#ffd38d'], ['minimum', '#96daf5']] as const) {
    ctx.strokeStyle = ctx.fillStyle = color
    ctx.lineWidth = 2
    let previous: [number, number] | null = null
    for (const [index, row] of props.rows.entries()) {
      const value = row[field]
      if (value == null) { previous = null; continue }
      const x = (index + 0.5) * step
      const height = y(value)
      if (previous) {
        ctx.beginPath()
        ctx.moveTo(...previous)
        const midpoint = (previous[0] + x) / 2
        ctx.bezierCurveTo(midpoint, previous[1], midpoint, height, x, height)
        ctx.stroke()
      }
      ctx.beginPath()
      ctx.arc(x, height, 2.5, 0, Math.PI * 2)
      ctx.fill()
      previous = [x, height]
    }
  }
}

let resize: ResizeObserver | undefined
onMounted(() => {
  if (!canvas.value) return
  resize = new ResizeObserver(draw)
  resize.observe(canvas.value)
  draw()
})
onUnmounted(() => resize?.disconnect())
watch(() => props.rows, draw, { flush: 'post' })
</script>

<template>
  <div class="temperature-trend" :style="{ height: chartHeight + 'px' }">
    <canvas ref="canvas" aria-hidden="true" />
    <div class="temperature-labels">
      <div v-for="day in rows" :key="day.date">
        <span class="maximum" :style="{ top: (day.maximum == null ? 14 : y(day.maximum) - 12) + 'px' }">
          <span class="weather-sr">最高温</span>{{ day.maximum == null ? '—' : Math.round(day.maximum) + '°' }}
        </span>
        <span class="minimum" :style="{ top: (day.minimum == null ? 88 : y(day.minimum) + 12) + 'px' }">
          <span class="weather-sr">最低温</span>{{ day.minimum == null ? '—' : Math.round(day.minimum) + '°' }}
        </span>
      </div>
    </div>
  </div>
</template>
