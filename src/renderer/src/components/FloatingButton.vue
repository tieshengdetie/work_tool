<script setup lang="ts">
import BrandMark from './BrandMark.vue'
import { desktop } from '../api'
let dragPromise: Promise<unknown> = Promise.resolve()
function startDrag(event: PointerEvent): void {
  if (event.button !== 0) return
  ;(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId)
  dragPromise = desktop.dragStart()
}
function endDrag(event: PointerEvent): void {
  const target = event.currentTarget as HTMLElement
  if (target.hasPointerCapture(event.pointerId)) target.releasePointerCapture(event.pointerId)
  dragPromise = dragPromise.then(() => desktop.dragEnd())
}
async function toggle(): Promise<void> { await dragPromise; await desktop.togglePanel() }
</script>
<template>
  <div class="floating-shell">
    <button class="floating-button" aria-label="打开应用列表，按住拖动" title="应用列表 · 点击打开，拖动贴边"
      @pointerdown="startDrag" @pointerup="endDrag" @pointercancel="endDrag" @click="toggle">
      <BrandMark width="25" height="25" />
    </button>
  </div>
</template>
