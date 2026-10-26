<script setup lang="ts">
import { queryEnvironment } from '../query-environment'
defineProps<{ disabled?: boolean }>()
</script>

<template>
  <div class="environment-switch" role="group" aria-label="查询环境">
    <span>查询环境</span>
    <button type="button" :disabled="disabled" :aria-pressed="queryEnvironment === 'test'" :class="{ active: queryEnvironment === 'test' }" @click="queryEnvironment = 'test'">测试环境</button>
    <button type="button" :disabled="disabled" :aria-pressed="queryEnvironment === 'production'" :class="{ active: queryEnvironment === 'production', production: queryEnvironment === 'production' }" @click="queryEnvironment = 'production'">正式环境</button>
  </div>
</template>

<style scoped>
.environment-switch { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; margin-bottom: 18px; font-size: 13px; }
.environment-switch > span { color: #757a85; margin-right: 6px; }
.environment-switch button { padding: 7px 14px; border: 1px solid #dfe2e9; border-radius: 5px; background: #fff; color: #686f7b; }
.environment-switch button.active { color: #394f96; border-color: #bdc9e7; background: #edf1fb; }
.environment-switch button.production { color: #8a5b22; border-color: #d9bf98; background: #faf3e7; }
</style>
