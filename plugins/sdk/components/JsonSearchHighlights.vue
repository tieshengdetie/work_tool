<script setup lang="ts">
import { computed } from 'vue'
import type { SearchMatch } from '../json-search'

const props = defineProps<{ text: string; matches: SearchMatch[]; current: number }>()
const segments = computed(() => {
  let offset = 0
  const parts = props.matches.map(match => {
    const before = props.text.slice(offset, match.start)
    offset = match.end
    return { before, text: props.text.slice(match.start, match.end), index: match.index }
  })
  return { parts, tail: props.text.slice(offset) }
})
</script>

<template>
  <span class="json-search-highlights" aria-hidden="true"><template v-for="part in segments.parts" :key="part.index">{{ part.before }}<mark :data-search-match="part.index" :class="{ 'current-match': part.index === current, 'empty-match': !part.text }">{{ part.text }}</mark></template>{{ segments.tail }}</span>
</template>

<style scoped>
.json-search-highlights {
  color: transparent;
  pointer-events: none;
  user-select: none;
}
mark {
  color: inherit;
  background: var(--amber-soft);
  border-radius: 2px;
  scroll-margin-inline-start: 84px;
}
.current-match { background: rgba(245, 158, 11, .42); }
.empty-match { position: relative; }
.empty-match::before {
  content: '';
  position: absolute;
  inset: 0 auto 0 0;
  border-left: 2px solid var(--amber);
}
.empty-match.current-match::before { border-color: var(--rose); }
</style>
