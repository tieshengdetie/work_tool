<script setup lang="ts">
import { queryEnvironment } from '../query-environment'
defineProps<{ disabled?: boolean }>()
</script>

<template>
  <div class="segmented environment-switch" role="group" aria-label="查询环境">
    <button type="button" :disabled="disabled" :aria-pressed="queryEnvironment === 'test'" :class="{ active: queryEnvironment === 'test' }" @click="queryEnvironment = 'test'">测试环境</button>
    <button type="button" :disabled="disabled" :aria-pressed="queryEnvironment === 'production'" :class="{ active: queryEnvironment === 'production', production: queryEnvironment === 'production' }" @click="queryEnvironment = 'production'"> <i class="status-dot" />正式环境</button>
  </div>
</template>

<style scoped>
.environment-switch .production { box-shadow: inset 0 0 0 1px var(--amber); }
.environment-switch .status-dot { color: var(--amber); }
</style>
