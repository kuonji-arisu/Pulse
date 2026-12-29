<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { deviceCommand, describeError } from "../../bridge";
import type { Device, Lighting } from "../../devices";
const props = defineProps<{ device: Device; lighting: Lighting }>();
const busy = ref(false);
const message = ref("");
type Confirmation = Lighting & { changedSeq: number };
const confirmed = ref<Confirmation>();
const lighting = computed(() => confirmed.value ?? props.lighting);
const mark = computed(
  () => confirmed.value?.changedSeq ?? props.device.edits.lighting,
);
const on = computed(
  () => lighting.value.backlight > 0 || lighting.value.indicator > 0,
);
const partial = computed(
  () => on.value && (!lighting.value.backlight || !lighting.value.indicator),
);
watch(
  () => props.device.edits.lighting,
  (seq) => {
    if (seq === null || (confirmed.value && seq >= confirmed.value.changedSeq))
      confirmed.value = undefined;
  },
);
let binding = 0;
watch([() => props.device.id, () => props.device.generation], () => {
  binding++;
  confirmed.value = undefined;
  busy.value = false;
  message.value = "";
});
async function toggle() {
  const { id, generation } = props.device;
  const changedSeq = mark.value;
  if (busy.value || changedSeq === null) return;
  const active = binding;
  busy.value = true;
  message.value = "";
  try {
    const { data } = await deviceCommand<{ kind: "light"; data: Confirmation }>(
      id,
      generation,
      {
        kind: "setLight",
        action: { enabled: !on.value, changedSeq },
      },
    );
    const snapshot = props.device.edits.lighting;
    if (
      active === binding &&
      snapshot !== null &&
      data.changedSeq > snapshot &&
      data.changedSeq >= changedSeq
    )
      confirmed.value = data;
  } catch (error) {
    if (active !== binding) return;
    message.value =
      error === "conflict"
        ? "灯光配置已变化，请检查后重试。"
        : error === "unconfirmed"
          ? "未能确认灯光状态，请刷新设备。"
          : describeError(error, "无法调节灯光，请唤醒键盘后重试。");
  } finally {
    if (active === binding) busy.value = false;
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
        :disabled="busy || mark === null"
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
