<script setup lang="ts">
import { Braces, CalendarDays, Clipboard, CloudSun, Database, Image, Scissors, ShieldCheck, StickyNote } from '@lucide/vue'
import type { Component } from 'vue'

const props = withDefaults(defineProps<{ id: string; src: string; size?: number }>(), { size: 40 })
const icons: Record<string, [Component, string, string]> = {
  authenticator: [ShieldCheck, '#0d9488', '#0f766e'],
  calendar: [CalendarDays, '#e11d48', '#f43f5e'],
  clipboard: [Clipboard, '#4f46e5', '#6366f1'],
  'json-tools': [Braces, '#0284c7', '#0ea5e9'],
  weather: [CloudSun, '#0ea5e9', '#2563eb'],
  'question-lookup': [Database, '#7c3aed', '#6d28d9'],
  'image-preview': [Image, '#059669', '#10b981'],
  screenshot: [Scissors, '#ea580c', '#f97316'],
  'example-notes': [StickyNote, '#64748b', '#475569'],
}
</script>

<template>
  <span v-if="Object.hasOwn(icons, id)" class="plugin-icon" aria-hidden="true"
    :style="{ width: `${size}px`, height: `${size}px`, background: `linear-gradient(135deg, ${icons[id][1]}, ${icons[id][2]})` }">
    <component :is="icons[id][0]" :size="Math.max(13, props.size / 2)" />
  </span>
  <img v-else :src="src" alt="" :width="size" :height="size" draggable="false" />
</template>

<style scoped>
.plugin-icon {
  display: grid;
  place-items: center;
  border-radius: 28%;
  color: white;
  flex: none;
  box-shadow: inset 0 1px 0 rgb(255 255 255 / 25%), 0 3px 8px rgb(0 0 0 / 12%);
}
img { flex: none; object-fit: contain; }
</style>
