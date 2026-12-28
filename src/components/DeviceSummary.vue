<script setup lang="ts">
import { Zap } from "@lucide/vue";
import type { DeviceStatus } from "../devices";
import DeviceIdentity from "./DeviceIdentity.vue";
import { usePanelStore } from "../store";
const store = usePanelStore();
defineProps<DeviceStatus>();
</script>
<template>
  <DeviceIdentity :device="device">
    <div class="link row">
      <span
        class="dot"
        :class="{ idle: !reporting || stale || reading.level === null }"
      />{{ statusLabel
      }}<span
        v-if="reading.dpi != null"
        :class="{ outdated: dpiStale || !reporting }"
        :title="dpiStale || !reporting ? '上次读数' : undefined"
        >· {{ reading.dpi }} DPI</span
      >
    </div>
    <template #trailing>
      <b :class="{ pending: reading.level === null }"
        ><Zap
          v-if="reporting && reading.charging && !stale"
          class="charge"
          fill="currentColor"
          aria-label="充电中"
        />{{ reading.level ?? "–" }}<em v-if="reading.level !== null">%</em></b
      >
    </template></DeviceIdentity
  >
  <div
    aria-hidden="true"
    class="track"
    :class="{
      old: stale || !reporting,
      low:
        !stale &&
        lowAlertEligible &&
        reading.level !== null &&
        reading.level <= (store.preferences?.threshold ?? -1),
    }"
  >
    <div :style="{ width: (reading.level ?? 0) + '%' }" />
  </div>
</template>
<style scoped>
.link {
  gap: 5px;
  white-space: nowrap;
  font-size: 12px;
  flex-wrap: wrap;
  row-gap: 0;
}
.outdated {
  text-decoration: underline dotted;
}
.dot {
  width: 7px;
  height: 7px;
  background: #39b566;
  border-radius: 50%;
}
.idle {
  background: #9baabc;
}
b {
  position: relative;
  font:
    600 29px/1 "Segoe UI Variable Display",
    "Segoe UI",
    sans-serif;
  letter-spacing: -1.1px;
  white-space: nowrap;
}
b.pending {
  color: var(--muted);
  font-size: 24px;
  font-weight: 500;
}
.charge {
  position: absolute;
  right: 0;
  top: -14px;
  color: #0db758;
  width: 14px;
  height: 14px;
}
em {
  font:
    500 16px "Segoe UI Variable Text",
    "Segoe UI",
    sans-serif;
  margin-left: 2px;
}
.track {
  margin-top: 13px;
  background: var(--track);
  height: 6px;
  border-radius: 6px;
}
.track div {
  background: var(--battery);
  border-radius: inherit;
  height: 100%;
  transition: width 0.35s ease;
}
.old div {
  background: #8b9db4;
}
.low div {
  background: #ec6a2d;
}
</style>
