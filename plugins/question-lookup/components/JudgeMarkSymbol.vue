<script setup lang="ts">
import type { JudgeStatus } from '../machine-judge'
defineProps<{ status: JudgeStatus }>()
</script>

<template>
  <svg class="judge-symbol" viewBox="0 0 96 64" aria-hidden="true" focusable="false" fill="currentColor">
    <!-- 封闭曲线模拟落笔、行笔与收笔的粗细变化。 -->
    <path v-if="status === 'true' || status === 'partial'" d="M8 39 C7 36 9 35 12 38 L27 51 C29 53 30 53 33 50 C49 33 67 15 87 8 C91 7 92 8 89 10 C68 20 50 38 34 55 C31 59 28 59 24 55 Z" />
    <path v-if="status === 'partial'" d="M46 15 C44 12 47 11 50 14 C57 22 66 32 75 41 C78 44 76 47 73 44 C63 35 54 25 46 15 Z" />
    <template v-if="status === 'false'">
      <path d="M21 13 C19 10 22 9 25 12 C39 22 56 39 74 51 C78 54 76 57 72 55 C54 44 37 27 23 16 Z" />
      <path d="M73 9 C76 7 78 9 75 12 C61 26 46 43 24 57 C20 59 18 57 22 54 C41 40 55 23 70 12 Z" />
    </template>
    <path v-if="status === 'unknown'" d="M36 21 C36 8 65 8 65 24 C65 35 49 36 49 46 M49 54 L49 55" fill="none" stroke="currentColor" stroke-width="4" stroke-linecap="round" />
  </svg>
</template>

<style scoped>
.judge-symbol { shape-rendering: geometricPrecision; color: inherit; display: inline-block; width: 1.5em; height: 1em; flex-shrink: 0; vertical-align: middle; overflow: visible; }
</style>
