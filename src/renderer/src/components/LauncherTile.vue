<script setup lang="ts">
import { Settings2, Star } from '@lucide/vue'
import PluginIcon from './PluginIcon.vue'
defineProps<{ id: string; name: string; description: string; pinned: boolean; canPin: boolean; busy: boolean }>()
defineEmits<{ launch: [id: string]; pin: [id: string] }>()
</script>

<template>
  <div class="launcher-tile">
    <button class="launcher-item" :aria-label="name" :title="description" :disabled="busy" @click="$emit('launch', id)">
      <span class="launcher-app-icon" :class="id === 'management' ? 'management-icon' : 'tool-icon'"><Settings2 v-if="id === 'management'" :size="21" /><PluginIcon v-else :id="id" :size="22" /></span>
      <span class="launcher-item-name">{{ name }}</span>
    </button>
    <button v-if="id !== 'management'" class="launcher-pin" :class="{ pinned }" :disabled="!canPin || busy" :aria-label="`${pinned ? '取消固定' : '固定'}${name}`" :title="canPin ? (pinned ? '取消固定' : '固定应用') : '连接默认数据库后可固定应用'" @click="$emit('pin', id)"><Star :size="12" /></button>
  </div>
</template>
