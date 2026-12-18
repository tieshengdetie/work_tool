<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'

const props = defineProps<{ url: string; x: number; y: number }>()
const viewport = ref({ width: window.innerWidth, height: window.innerHeight })
const size = ref<{ width: number; height: number } | null>(null)
const failed = ref(false)
const layout = computed(() => {
  const margin = 16, gap = 18
  const maxWidth = Math.max(1, Math.min(1100, viewport.value.width - margin * 2))
  const maxHeight = Math.max(1, viewport.value.height - margin * 2)
  const scale = size.value ? Math.min(maxWidth / size.value.width, maxHeight / size.value.height) : 1
  const width = size.value ? size.value.width * scale : Math.min(500, maxWidth)
  const height = size.value ? size.value.height * scale : Math.min(100, maxHeight)
  const x = props.x + gap + width <= viewport.value.width - margin ? props.x + gap : props.x - gap - width
  const y = props.y + gap + height <= viewport.value.height - margin ? props.y + gap : props.y - gap - height
  return {
    width: `${width}px`, height: `${height}px`,
    left: `${Math.max(margin, Math.min(x, viewport.value.width - width - margin))}px`,
    top: `${Math.max(margin, Math.min(y, viewport.value.height - height - margin))}px`,
  }
})
function loaded(event: Event): void {
  const image = event.target as HTMLImageElement
  if (image.naturalWidth && image.naturalHeight) size.value = { width: image.naturalWidth, height: image.naturalHeight }
}
function resize(): void { viewport.value = { width: window.innerWidth, height: window.innerHeight } }
onMounted(() => window.addEventListener('resize', resize))
onUnmounted(() => window.removeEventListener('resize', resize))
</script>

<template>
  <Teleport to="body">
    <div class="json-image-preview" :style="layout" role="tooltip" aria-label="JSON 图片预览">
      <span v-if="failed" class="preview-message">图片加载失败</span>
      <template v-else>
        <span v-if="!size" class="preview-message">正在加载图片…</span>
        <img :src="url" alt="JSON 图片预览" :class="{ pending: !size }" referrerpolicy="no-referrer" @load="loaded" @error="failed = true" />
      </template>
    </div>
  </Teleport>
</template>

<style scoped>
.json-image-preview { position: fixed; z-index: 100; overflow: hidden; border-radius: var(--radius-md); background: var(--bg-surface); box-shadow: 0 0 0 1px var(--border-strong), var(--shadow-lg); pointer-events: none; }
.json-image-preview img { display: block; width: 100%; height: 100%; object-fit: contain; }
.json-image-preview img.pending { opacity: 0; }
.preview-message { position: absolute; inset: 0; display: grid; place-items: center; color: var(--text-muted); font-size: 13px; }
</style>
