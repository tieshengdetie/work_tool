<script setup lang="ts">
import { computed, ref } from 'vue'
import { ArrowLeft, ShieldCheck } from '@lucide/vue'
import { plugins } from '../../../shared/plugins'
import type { DatabaseProfile } from '../../../shared/types'
import DatabaseForm from './DatabaseForm.vue'
import QueryEnvironmentSwitch from './QueryEnvironmentSwitch.vue'
import QuestionDatabaseSettings from './QuestionDatabaseSettings.vue'

const props = defineProps<{ id: string; profile: DatabaseProfile | null; configured: boolean }>()
const emit = defineEmits<{ back: []; saved: [] }>()
const plugin = computed(() => plugins.find(item => item.id === props.id))
const connectionBusy = ref(false)
</script>

<template>
  <section class="plugin-settings-page">
    <div class="plugin-toolbar"><button class="text-button" @click="emit('back')"><ArrowLeft :size="15" />返回应用</button></div>
    <header class="page-heading"><div><h1>{{ plugin?.name }} · 设置</h1><p>此处的配置仅用于当前插件。</p></div></header>
    <template v-if="id === 'question-lookup'">
      <QueryEnvironmentSwitch :disabled="connectionBusy" />
      <QuestionDatabaseSettings @saved="emit('saved')" @busy="connectionBusy = $event" />
    </template>
    <section v-else-if="plugin?.externalDatabase" class="settings-card">
      <DatabaseForm :scope="`plugin:${id}`" :profile="profile" :configured="configured" @saved="emit('saved')" />
    </section>
    <div v-else class="empty-state"><h2>此插件暂无可配置项</h2></div>
    <div v-if="plugin?.externalDatabase" class="settings-footnote"><ShieldCheck :size="16" /><p>外部数据源仅供当前插件查询。插件的运行数据和配置数据统一保存在应用默认数据库，连接账号和密码在本机加密保存。</p></div>
  </section>
</template>
