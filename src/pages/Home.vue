<script setup lang="ts">
import { useRouter } from "vue-router";
import { RefreshCw } from "@lucide/vue";
import { usePanelStore } from "../store";
import DeviceCard from "../components/DeviceCard.vue";
const store = usePanelStore();
const router = useRouter();
</script>
<template>
  <div class="cards scroll">
    <div v-if="store.writeWarning" class="notice caption" role="alert">
      有 DPI 修改未能确认，请在原鼠标上重新读取档位。<button
        @click="store.acknowledgeWrite"
      >
        知道了
      </button>
    </div>
    <div
      v-if="store.discovery === 'failed'"
      class="empty caption surface"
      role="status"
    >
      检测设备失败，正在自动重试。{{
        store.statuses.length ? "已保留设备列表。" : ""
      }}
    </div>
    <div
      v-else-if="!store.loadError && store.discovery === 'starting'"
      class="empty caption surface"
      role="status"
    >
      正在检测设备…
    </div>
    <div
      v-else-if="!store.loadError && !store.statuses.length"
      class="empty caption surface"
    >
      未检测到支持的设备，请连接设备后刷新。
    </div>
    <div
      v-if="store.failedAlerts.length"
      class="empty caption surface"
      role="status"
    >
      低电量提醒发送失败，请检查系统通知设置。
    </div>
    <div
      v-if="store.error && !store.preferences"
      class="notice caption"
      role="alert"
    >
      无法读取通知设置。<button @click="router.replace('/settings')">
        查看设置
      </button>
    </div>
    <DeviceCard
      v-for="status in store.statuses"
      :key="status.device.id"
      v-bind="status"
      @open="
        router.replace({ name: 'device', params: { id: status.device.id } })
      "
    />
  </div>
  <footer class="row caption">
    <button
      title="重新检测设备，主动上报的设备将等待下次读数"
      :disabled="store.refreshing"
      @click="store.refresh"
    >
      <RefreshCw :class="{ spin: store.refreshing }" />{{
        store.refreshing ? "正在刷新" : "刷新设备"
      }}
    </button>
    <span role="status">{{ store.refreshMessage || store.updated }}</span>
  </footer>
</template>
<style scoped>
.empty {
  padding: 20px;
}
.cards {
  display: grid;
  grid-auto-rows: max-content;
  gap: 12px;

  flex: 1;
  margin: -3px;
  padding: 3px;
}
footer {
  flex: none;
  height: 56px;
  justify-content: space-between;
  padding-inline: 5px 14px;
}
.lucide {
  width: 16px;
  height: 16px;
}
.spin {
  animation: rotate 1s infinite;
}
@keyframes rotate {
  to {
    transform: rotate(360deg);
  }
}
</style>
