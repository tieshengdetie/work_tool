<script setup lang="ts">
import { Search } from '@lucide/vue'
</script>

<template>
  <label class="search-box"><Search :size="16" aria-hidden="true" /><slot /></label>
</template>
