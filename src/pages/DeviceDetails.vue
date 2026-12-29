<script setup lang="ts">
import { computed } from "vue";
import { usePanelStore } from "../store";
import PanelPage from "../components/PanelPage.vue";
import DeviceSummary from "../components/DeviceSummary.vue";
import { can } from "../devices";
import LightingControl from "../features/lighting/LightingControl.vue";
import DpiControl from "../features/dpi/DpiControl.vue";
const props = defineProps<{ id: string }>();
const store = usePanelStore();
const status = computed(() =>
  store.statuses.find((s) => s.device.id === props.id),
);
</script>
<template>
  <PanelPage>
    <template v-if="status">
      <DeviceSummary v-bind="status" />
      <p v-if="status.hint" class="caption" role="status">{{ status.hint }}</p>
      <p
        v-if="store.failedAlerts.includes(status.device.id)"
        class="caption"
        role="status"
      >
        此设备的低电量提醒发送失败，请检查系统通知设置。
      </p>
      <LightingControl
        v-if="
          status.lighting && status.reporting && can(status.device, 'setLight')
        "
        :device="status.device"
        :lighting="status.lighting"
        :key="status.device.generation"
      />
      <DpiControl
        v-if="status.reporting && can(status.device, 'inspectStages')"
        :key="status.device.generation"
        :device="status.device"
      />
      <dl class="caption">
        <dt>制造商</dt>
        <dd>{{ status.device.manufacturer }}</dd>
        <dt>更新方式</dt>
        <dd>
          {{
            status.device.pollSeconds
              ? "每 " + status.device.pollSeconds + " 秒查询"
              : "设备主动上报"
          }}
        </dd>
        <dt>电量更新</dt>
        <dd>{{ status.age }}</dd>
        <template v-if="status.dpiAge">
          <dt>DPI 更新</dt>
          <dd>{{ status.dpiAge }}</dd>
        </template>
        <template
          v-if="status.reading.link && (status.stale || !status.reporting)"
          ><dt>上次连接方式</dt>
          <dd>{{ status.reading.link }}</dd></template
        >
      </dl>
    </template>
    <p v-else-if="!store.loadError" class="caption" role="status">
      设备已断开。重新连接后，请返回首页查看。
    </p>
  </PanelPage>
</template>
<style scoped>
dl {
  display: grid;
  grid-template-columns: auto 1fr;
  row-gap: 18px;
  border-top: 1px solid var(--line);
  padding-top: 20px;
  margin: 20px 0;
}
dd {
  margin: 0;
  text-align: right;
  color: var(--ink);
}
</style>
