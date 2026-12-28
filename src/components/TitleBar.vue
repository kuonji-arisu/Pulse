<script setup lang="ts">
import { Activity, ChevronLeft, Settings, Pin, X } from "@lucide/vue";
defineProps<{ title: string; home: boolean; pinned: boolean }>();
defineEmits<{ back: []; settings: []; pin: []; hide: [] }>();
</script>
<template>
  <header class="row">
    <Activity v-if="home" class="logo" />
    <button v-else class="back" title="返回" @click="$emit('back')">
      <ChevronLeft />
    </button>
    <h1>{{ title }}</h1>
    <button v-if="home" title="设置" @click="$emit('settings')">
      <Settings />
    </button>
    <button
      :title="pinned ? '取消固定' : '固定面板'"
      :aria-pressed="pinned"
      @click="$emit('pin')"
    >
      <Pin />
    </button>
    <button class="close" title="收起到托盘" @click="$emit('hide')">
      <X />
    </button>
  </header>
</template>
<style scoped>
header {
  gap: 4px;
  flex: none;
  height: 52px;
  padding-inline: 10px 4px;
}
.logo {
  color: var(--blue);
  width: 25px;
  height: 25px;
  stroke-width: 2.3;
}
header button {
  width: 36px;
}
header button .lucide {
  width: 18px;
  height: 18px;
}
header button[aria-pressed="false"] .lucide {
  transform: rotate(42deg);
}
header button[aria-pressed="true"] {
  background: var(--wash);
  color: var(--blue);
}
.close {
  --button-hover: #c42b1c;
  --button-active: #aa2117;
}
.close:hover {
  color: white;
}
button.back {
  margin-left: -7px;
}
h1 {
  font-size: 18px;
  font-weight: 600;
  margin: 0 auto 0 4px;
  letter-spacing: -0.3px;
}
</style>
