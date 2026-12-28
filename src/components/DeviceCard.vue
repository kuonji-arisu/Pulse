<script setup lang="ts">
import type { DeviceStatus } from "../devices";
import DeviceSummary from "./DeviceSummary.vue";

const status = defineProps<DeviceStatus>();
defineEmits<{ open: [] }>();
</script>
<template>
  <article
    :title="
      reading.time
        ? '电量更新 · ' + new Date(reading.time * 1000).toLocaleString()
        : age
    "
    class="surface"
    role="button"
    tabindex="0"
    :aria-label="'查看 ' + device.name + ' 详情'"
    @keydown.enter.prevent="$emit('open')"
    @keydown.space.prevent
    @keyup.space.prevent="$emit('open')"
    @click="$emit('open')"
  >
    <DeviceSummary v-bind="status" />
  </article>
</template>
<style scoped>
article {
  padding: 15px 14px 20px;
  transition:
    background-color var(--duration),
    box-shadow var(--duration),
    transform 100ms ease-out;
}
article:hover {
  background-color: color-mix(in srgb, var(--card), white 8%);
  box-shadow:
    var(--shadow),
    inset 0 0 0 1px var(--line);
}
article:active {
  background-color: color-mix(in srgb, var(--card), var(--ink) 4%);
  transform: scale(0.993);
}
article:focus-visible {
  outline: 2px solid var(--blue);
  outline-offset: 1px;
}
</style>
