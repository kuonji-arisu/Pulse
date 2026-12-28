<script setup lang="ts">
import { computed, onUnmounted, ref } from "vue";
import { useEventListener, useTimeoutFn } from "@vueuse/core";
import { useRoute, useRouter } from "vue-router";
import {
  onOpened,
  onDevices,
  onReadings,
  hidePanel,
  describeError,
} from "./bridge";
import { usePanelStore } from "./store";
import TitleBar from "./components/TitleBar.vue";

const store = usePanelStore();
const route = useRoute();
const router = useRouter();
const title = computed(() => String(route.meta.title ?? "Pulse"));
function home() {
  if (route.name !== "home") void router.replace("/");
}
function hide() {
  store.pause();
  void hidePanel().catch((e) => {
    store.panelError = describeError(e, "收起失败，请重试。");
    void store.load();
  });
}
const blur = useTimeoutFn(
  () => {
    if (!store.pinned && !document.hasFocus()) hide();
  },
  200,
  { immediate: false },
);
useEventListener(window, "blur", () => blur.start());
useEventListener(window, "focus", () => blur.stop());
useEventListener(window, "keydown", (event) => {
  if (event.key === "Escape") route.name === "home" ? hide() : home();
});
const subscriptionError = ref(false);
function reload() {
  window.location.reload();
}
const subscriptions = [
  onDevices(store.apply),
  onReadings(store.readings),
  onOpened(() => {
    home();
    void store.load();
  }),
];
let disposed = false;
void Promise.allSettled(subscriptions).then((results) => {
  if (disposed) return;
  subscriptionError.value = results.some((r) => r.status === "rejected");
  void store.load();
});
onUnmounted(() => {
  disposed = true;
  for (const pending of subscriptions)
    void pending.then((stop) => stop()).catch(console.error);
});
</script>
<template>
  <main class="panel" :data-theme="store.theme">
    <TitleBar
      :title="title"
      :home="route.name === 'home'"
      :pinned="store.pinned"
      @pin="store.togglePin"
      @back="home"
      @settings="router.replace('/settings')"
      @hide="hide"
    />
    <div class="notice caption" role="alert" v-if="subscriptionError">
      实时更新不可用。<button @click="reload">重新加载</button>
    </div>
    <div class="notice caption" role="alert" v-else-if="store.panelError">
      {{ store.panelError }}<button @click="store.panelError = ''">关闭</button>
    </div>
    <div
      class="notice caption"
      role="alert"
      v-if="store.loadError && route.name !== 'settings'"
    >
      无法同步设备状态。<button @click="store.load">重试</button>
    </div>
    <RouterView :key="route.path" />
  </main>
</template>
<style scoped>
.panel {
  height: 100vh;
  padding-inline: var(--gutter);
  display: flex;
  flex-direction: column;
  background: var(--surface);
  color: var(--ink);
  border-radius: 8px;
}
</style>
