<script setup lang="ts">
import { plugins } from '../../../shared/plugins'
import PluginHost from './PluginHost.vue'
const id = new URLSearchParams(location.search).get('plugin') ?? ''
</script>
<template>
  <div class="detached-shell" :class="{ 'json-shell': id === 'json-tools' }"><PluginHost v-if="plugins.some(plugin => plugin.id === id)" :id="id" detached /><div v-else class="empty-state">未知插件</div></div>
</template>
