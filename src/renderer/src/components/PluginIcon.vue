<script setup lang="ts">
import { CalendarDays, Database, FileJson } from '@lucide/vue'
defineProps<{ id: string; size?: number }>()
</script>

<template><FileJson v-if="id === 'json-tools'" :size="size ?? 22" /><CalendarDays v-else-if="id === 'calendar'" :size="size ?? 22" /><Database v-else :size="size ?? 22" /></template>
