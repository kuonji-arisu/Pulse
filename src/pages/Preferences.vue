<script setup lang="ts">
import { Sun, Moon, Monitor } from "@lucide/vue";
import { ref, watch } from "vue";
import RangeField from "../components/RangeField.vue";
import PanelPage from "../components/PanelPage.vue";
import { usePanelStore } from "../store";

const store = usePanelStore();
const threshold = ref<number>();
watch(
  () => store.preferences?.threshold,
  (value) => (threshold.value = value),
  { immediate: true },
);
async function save(value: number) {
  if (!store.preferences) return;
  await store.syncPreferences({ ...store.preferences, threshold: value });
  threshold.value = store.preferences.threshold;
}
const themes = [
  { id: "light", label: "浅色", icon: Sun },
  { id: "dark", label: "深色", icon: Moon },
  { id: "auto", label: "跟随系统", icon: Monitor },
];
</script>
<template>
  <PanelPage>
    <h2 class="heading">外观</h2>
    <div class="switch" role="group" aria-label="外观">
      <button
        v-for="theme in themes"
        :key="theme.id"
        :aria-pressed="store.theme === theme.id"
        @click="store.theme = theme.id"
      >
        <component :is="theme.icon" />{{ theme.label }}
      </button>
    </div>

    <section v-if="store.preferences">
      <div class="row notification">
        <h2 class="heading">低电量提醒</h2>
        <button
          class="toggle"
          role="switch"
          aria-label="低电量提醒"
          :aria-checked="store.preferences.enabled"
          :disabled="store.saving"
          @click="
            store.syncPreferences({
              ...store.preferences,
              enabled: !store.preferences.enabled,
            })
          "
        ></button>
      </div>
      <p class="caption">
        电量降至阈值时提醒一次。能检测充电状态的设备在充电时不提醒。
      </p>
      <RangeField
        label="提醒阈值"
        unit="%"
        v-model="threshold"
        :min="1"
        :max="100"
        start="1%"
        end="100%"
        :disabled="store.saving"
        @commit="save"
      />
    </section>
    <div v-if="store.error" class="notice caption" role="alert">
      {{ store.error
      }}<button
        v-if="!store.preferences"
        :disabled="store.saving"
        @click="store.syncPreferences()"
      >
        重试
      </button>
    </div>
  </PanelPage>
</template>
<style scoped>
.switch {
  display: flex;
  padding: 4px;
  background: var(--wash);
  border-radius: 10px;
  margin: 14px 0 24px;
}
.switch button {
  flex: 1 0 auto;
  font-size: var(--caption);
  gap: 5px;
  padding: 0;
}
.lucide {
  width: 16px;
}
.switch button[aria-pressed="true"] {
  background: var(--card);
  color: var(--blue);
  box-shadow: 0 1px 5px #102b5020;
}

section {
  border-top: 1px solid var(--line);
  padding-top: 24px;
}
.notification {
  justify-content: space-between;
}
p {
  margin: 8px 0 24px;
}
.toggle {
  width: 40px;
  height: 22px;
  border-radius: 12px;
  padding: 3px;
  justify-content: flex-start;
  --button-bg: var(--muted);
  --button-hover: var(--muted);
}
.toggle[aria-checked="true"] {
  --button-bg: var(--primary);
  --button-hover: var(--primary-hover);
}
.toggle:before {
  content: "";
  background: white;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  transition: transform var(--duration);
}
.toggle[aria-checked="true"]:before {
  transform: translateX(18px);
}
</style>
