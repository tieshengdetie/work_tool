<script setup lang="ts">
import { CalendarDays, Database } from '@lucide/vue'
defineProps<{ id: string; size?: number }>()
</script>

<template><CalendarDays v-if="id === 'calendar'" :size="size ?? 22" /><Database v-else :size="size ?? 22" /></template>
