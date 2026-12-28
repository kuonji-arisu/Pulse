<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  describeError,
  dpi,
  type DpiAction,
  type DpiSettings,
} from "../bridge";
import type { Device } from "../devices";
const props = defineProps<{ device: Device; current: number | null }>();
const config = ref<DpiSettings>();
const value = ref<number | string>("");
const index = ref(0);
const busy = ref(false);
const message = ref("");
const switching = computed(() => index.value !== config.value?.active);
const canApply = computed(() => {
  const c = config.value;
  return (
    c &&
    !busy.value &&
    (switching.value ||
      (typeof value.value === "number" &&
        Number.isInteger(value.value) &&
        value.value >= 1 &&
        value.value <= c.max &&
        (value.value !== c.stages[c.active] || c.split)))
  );
});
let observedDuringRequest = false;
function invalidate() {
  config.value = undefined;
  message.value = "DPI 已变化，请重新读取档位。";
}
watch(
  () => props.current,
  (next) => {
    if (busy.value) {
      observedDuringRequest = true;
      return;
    }
    const c = config.value;
    if (c && next !== c.stages[c.active]) invalidate();
  },
);
async function run(action: DpiAction) {
  if (busy.value) return;
  observedDuringRequest = false;
  busy.value = true;
  message.value = "";
  try {
    const c = await dpi(props.device.id, props.device.generation, action);
    if (observedDuringRequest && props.current !== c.stages[c.active]) {
      invalidate();
      return;
    }
    config.value = c;
    index.value = c.active;
    value.value = c.stages[c.active];
    if (action.kind !== "inspect") message.value = "已应用";
  } catch (error) {
    config.value = undefined;
    message.value = describeError(error, "无法确认当前 DPI，请重新读取。");
  } finally {
    busy.value = false;
  }
}
function apply() {
  const c = config.value;
  if (!c || !canApply.value) return;
  void run(
    switching.value
      ? { kind: "select", index: index.value, revision: c.revision }
      : { kind: "set", value: Number(value.value), revision: c.revision },
  );
}
</script>
<template>
  <form @submit.prevent="apply" :aria-busy="busy">
    <div class="row">
      <strong class="heading">DPI</strong>
      <button
        type="button"
        class="read"
        :disabled="busy"
        @click="run({ kind: 'inspect' })"
      >
        {{ busy ? "处理中…" : config ? "重新读取" : "读取档位" }}
      </button>
    </div>
    <div v-if="config" class="row controls">
      <select
        aria-label="DPI 档位"
        v-model="index"
        :disabled="busy"
        @change="message = ''"
      >
        <option v-for="(stage, i) in config.stages" :key="i" :value="i">
          第 {{ i + 1 }} 档 · {{ stage }}
        </option>
      </select>
      <input
        v-if="!switching"
        aria-label="当前档位 DPI"
        type="number"
        min="1"
        :max="config.max"
        required
        v-model="value"
        @input="message = ''"
        :disabled="busy"
      />
      <button class="apply" :disabled="!canApply">
        {{ switching ? "切换档位" : "应用" }}
      </button>
    </div>
    <p v-if="config?.split && !switching" class="caption">
      当前两轴灵敏度不同，应用后将统一为输入值。
    </p>
    <p v-if="message" class="caption" role="status">{{ message }}</p>
  </form>
</template>
<style scoped>
form {
  margin-top: 18px;
  border-top: 1px solid var(--line);
  padding-top: 12px;
}
.read {
  margin-left: auto;
  color: var(--blue);
  font-size: var(--caption);
}
.controls {
  margin-top: 8px;
  gap: 7px;
}
select,
input {
  font: inherit;
  color: inherit;
  background: var(--card);
  border: 1px solid var(--line);
  border-radius: var(--control-radius);
  height: 32px;
  min-width: 0;
  padding-inline: 6px;
}
select {
  flex: 1;
}
option {
  background: Canvas;
  color: CanvasText;
}
input {
  width: 75px;
  cursor: text;
}
.apply {
  --button-bg: var(--primary);
  --button-hover: var(--primary-hover);
  --button-active: var(--primary);
  color: white;
  min-width: 50px;
}
:disabled {
  opacity: 0.55;
}
p {
  margin: 8px 0 0;
}
</style>
