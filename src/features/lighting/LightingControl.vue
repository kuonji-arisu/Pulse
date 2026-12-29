<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { deviceCommand, describeError } from "../../bridge";
import type { Device, Lighting } from "../../devices";
const props = defineProps<{ device: Device; lighting: Lighting }>();
const busy = ref(false);
const message = ref("");
const on = computed(
  () => props.lighting.backlight > 0 || props.lighting.indicator > 0,
);
const partial = computed(
  () => on.value && (!props.lighting.backlight || !props.lighting.indicator),
);
watch(
  () => props.device.edits.lighting,
  () => {
    if (!busy.value) message.value = "";
  },
);
async function toggle() {
  const { id, generation, edits } = props.device;
  if (busy.value || edits.lighting === null) return;
  busy.value = true;
  message.value = "";
  try {
    await deviceCommand(id, generation, {
      kind: "setLight",
      action: { enabled: !on.value, changedSeq: edits.lighting },
    });
  } catch (error) {
    message.value =
      error === "conflict"
        ? "灯光配置已变化，请检查后重试。"
        : error === "unconfirmed"
          ? "未能确认灯光状态，请刷新设备。"
          : describeError(error, "无法调节灯光，请唤醒键盘后重试。");
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <section>
    <div class="row">
      <div>
        <h2 class="heading">键盘灯光</h2>
        <p class="caption">
          {{
            partial
              ? lighting.backlight
                ? "仅背光灯开启"
                : "仅指示灯开启"
              : "背光灯和指示灯"
          }}
        </p>
      </div>
      <button
        type="button"
        class="toggle"
        role="switch"
        aria-label="背光灯和指示灯"
        :aria-checked="on"
        :disabled="busy || device.edits.lighting === null"
        @click="toggle"
      />
    </div>
    <p v-if="message" class="caption" role="status">{{ message }}</p>
  </section>
</template>
<style scoped>
section {
  margin-top: 18px;
  border-top: 1px solid var(--line);
  padding-top: 16px;
}
.row {
  justify-content: space-between;
}
p {
  margin: 4px 0 0;
}
</style>
