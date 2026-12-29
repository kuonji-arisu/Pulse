<script setup lang="ts">
import type { Device } from "../devices";
import { Cable, Mouse } from "@lucide/vue";
const artwork: Record<string, string> = {
  "rapoo-v3-pro": "mouse",
  "mchose-g87-v2": "keyboard",
};
defineProps<{ device: Device }>();
</script>
<template>
  <div class="identity row">
    <span
      v-if="artwork[device.model]"
      aria-hidden="true"
      class="product"
      :class="artwork[device.model]"
    />
    <Mouse v-else-if="device.kind === 'mouse'" aria-hidden="true" />
    <Cable v-else aria-hidden="true" />
    <div class="name">
      <h2 class="heading">{{ device.name }}</h2>
      <div class="caption"><slot /></div>
    </div>
    <slot name="trailing" />
  </div>
</template>
<style scoped>
.identity {
  min-height: 72px;
  gap: 9px;
}
.name {
  min-width: 0;
  flex: 1;
}
.heading {
  line-height: 20px;
  font-size: 14px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  letter-spacing: -0.1px;
}
.caption {
  margin-top: 2px;
  line-height: 18px;
}
.product {
  background: url("/devices.png") no-repeat;
  flex: none;
  width: 94px;
  zoom: 0.77;

  filter: drop-shadow(0 2px 2px #10213417);
}
.mouse {
  height: 64px;
  background-size: 218px auto;
  background-position: -3px -43px;
}
.keyboard {
  height: 48px;
  background-size: 180px auto;
  background-position: -80px -37px;
}
</style>
