<script setup lang="ts">
import { onUnmounted, ref, watch } from 'vue'
import type { PluginConnection } from '../../../src/shared/types'
import { desktop, unwrap } from '../../sdk/desktop'
import { environmentLabel, queryEnvironment, questionDatabaseScope } from '../query-environment'
import DatabaseForm from '../../sdk/components/DatabaseForm.vue'

const emit = defineEmits<{ saved: []; busy: [value: boolean] }>()
const connection = ref<PluginConnection | null>(null)
const loading = ref(false)
const error = ref('')
let revision = 0
async function load(): Promise<void> {
  const current = ++revision
  connection.value = null; error.value = ''; loading.value = true
  try {
    const result = unwrap(await desktop.pluginConnection('question-lookup', queryEnvironment.value))
    if (current === revision) connection.value = result
  } catch (reason) { if (current === revision) error.value = (reason as Error).message }
  finally { if (current === revision) loading.value = false }
}
async function saved(): Promise<void> { await load(); emit('saved') }
watch(queryEnvironment, load, { immediate: true, flush: 'sync' })
onUnmounted(() => { revision += 1 })
</script>

<template>
  <section class="settings-card" aria-label="数据库环境配置">
    <p class="environment-description">{{ environmentLabel(queryEnvironment) }}数据库 · 两套连接分别保存</p>
    <p v-if="loading" role="status">正在读取连接设置…</p>
    <div v-else-if="error" class="inline-message error" role="alert">{{ error }} <button type="button" class="text-button" @click="load">重新读取</button></div>
    <DatabaseForm v-else :key="queryEnvironment" :scope="questionDatabaseScope(queryEnvironment)" :profile="connection?.profile ?? null" :configured="connection?.configured" @saved="saved" @busy="emit('busy', $event)" />
  </section>
</template>

<style scoped>
.environment-description { margin-bottom: 18px; color: #757a85; font-size: 13px; }
</style>
