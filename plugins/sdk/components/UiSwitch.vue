<script setup lang="ts">
const checked = defineModel<boolean>({ required: true })
</script>

<template>
  <input v-model="checked" type="checkbox" class="switch" role="switch" />
</template>
