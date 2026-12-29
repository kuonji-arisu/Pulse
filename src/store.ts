import { computed, ref, shallowRef } from "vue";
import { defineStore } from "pinia";
import { useStorage, useIntervalFn, useTimeoutFn } from "@vueuse/core";
import { latestUpdate, present, type PanelSnapshot } from "./devices";
import * as bridge from "./bridge";
export const usePanelStore = defineStore("panel", () => {
  const panelError = ref("");
  const loadError = ref(false);
  const theme = useStorage("theme", "light");
  const preferences = ref<bridge.Preferences>();
  const saving = ref(false);
  const error = ref("");
  async function syncPreferences(next?: bridge.Preferences) {
    if (saving.value) return;
    saving.value = true;
    try {
      preferences.value = await bridge.preferences(next);
      error.value = "";
    } catch (e) {
      error.value = bridge.describeError(
        e,
        next ? "保存失败，请重试。" : "读取设置失败，请重试。",
      );
    } finally {
      saving.value = false;
    }
  }
  void syncPreferences();
  const pinned = ref(false);
  let pinRevision = 0;
  void bridge.panel
    .isAlwaysOnTop()
    .then((value) => {
      if (!pinRevision) pinned.value = value;
    })
    .catch(() => {
      if (!pinRevision) panelError.value = "无法确认置顶状态。";
    });
  const refreshing = ref(false);
  const snapshot = shallowRef<PanelSnapshot>({
    version: -1,
    devices: [],
    discovery: "starting",
    failedAlerts: [],
    writeWarning: null,
  });
  const writeWarning = computed(() => snapshot.value.writeWarning);
  async function acknowledgeWrite() {
    const id = writeWarning.value;
    if (id == null) return;
    try {
      await bridge.acknowledgeWrite(id);
    } catch (e) {
      panelError.value = bridge.describeError(e, "无法关闭提醒，请重试。");
    }
  }
  const devices = computed(() => snapshot.value.devices);
  const discovery = computed(() => snapshot.value.discovery);
  const failedAlerts = computed(() =>
    preferences.value?.enabled ? snapshot.value.failedAlerts : [],
  );
  const clock = ref(Date.now());
  const { pause, resume } = useIntervalFn(() => {
    clock.value = Date.now();
  }, 10000);
  const now = computed(() => clock.value / 1000);
  const statuses = computed(() =>
    devices.value.map((d) => present(d, now.value)),
  );
  const updated = computed(() => latestUpdate(devices.value, now.value));
  let loadRequest = 0;
  function apply(next: PanelSnapshot) {
    if (next.version < snapshot.value.version) return;
    loadRequest++;
    clock.value = Date.now();
    snapshot.value = next;
    loadError.value = false;
  }
  async function load() {
    resume();
    const before = ++loadRequest;
    try {
      const next = await bridge.snapshot();
      apply(next);
    } catch (e) {
      if (loadRequest === before) loadError.value = true;
      console.error(e);
    }
  }
  const refreshMessage = ref("");
  const { start: clearMessage } = useTimeoutFn(
    () => {
      refreshMessage.value = "";
    },
    3000,
    { immediate: false },
  );
  async function refresh() {
    if (refreshing.value) return;
    refreshing.value = true;
    refreshMessage.value = "";
    try {
      await bridge.refresh();
      await load();
      if (!loadError.value)
        refreshMessage.value = devices.value.length
          ? "已检测，等待读数"
          : "检测完成";
    } catch (e) {
      refreshMessage.value = bridge.describeError(e, "检测失败，请重试");
    } finally {
      refreshing.value = false;
      clearMessage();
    }
  }
  async function togglePin() {
    const id = ++pinRevision;
    const next = !pinned.value;
    try {
      await bridge.panel.setAlwaysOnTop(next);
      if (id === pinRevision) {
        pinned.value = next;
        panelError.value = "";
      }
    } catch (e) {
      if (id === pinRevision)
        panelError.value = bridge.describeError(e, "置顶操作失败，请重试。");
    }
  }
  return {
    theme,
    discovery,
    failedAlerts,
    writeWarning,
    acknowledgeWrite,
    loadError,
    panelError,
    preferences,
    saving,
    error,
    syncPreferences,
    pinned,
    refreshing,
    refreshMessage,
    statuses,
    updated,
    apply,

    load,
    refresh,
    togglePin,
    pause,
  };
});
