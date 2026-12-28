<script setup lang="ts">
import { useId, computed } from "vue";
const props = defineProps<{
  label: string;
  min: number;
  max: number;
  start: string;
  end: string;
  unit?: string;
  disabled?: boolean;
}>();
const emit = defineEmits<{ commit: [value: number] }>();
const value = defineModel<number>();
const id = useId();
const percent = computed(
  () =>
    (((value.value ?? props.min) - props.min) / (props.max - props.min)) * 100,
);
</script>
<template>
  <div>
    <label class="row" :for="id"
      >{{ label }}<output>{{ value ?? "–" }}{{ unit }}</output></label
    >
    <div class="slider">
      <div class="rail"><div :style="{ width: percent + '%' }" /></div>
      <input
        :id="id"
        :aria-label="label"
        type="range"
        :min="min"
        :max="max"
        :disabled="disabled || value === undefined"
        v-model.number="value"
        :aria-valuetext="String(value) + (unit ?? '')"
        @change="value !== undefined && emit('commit', value)"
      />
    </div>
    <div class="scale row caption">
      <span>{{ start }}</span><span>{{ end }}</span>
    </div>
  </div>
</template>
<style scoped>
output {
  color: var(--blue);
}
label {
  justify-content: space-between;
}
output {
  font-weight: 600;
  font-size: 16px;
}
.slider {
  position: relative;
  margin-top: 10px;
}
.rail {
  position: absolute;
  inset: 10px 9px;
  background: light-dark(#a6b1bd, #78808b);
  border-radius: 4px;
}
.rail div {
  height: 100%;
  border-radius: inherit;
  background: var(--blue);
}
.scale {
  justify-content: space-between;
  margin: 2px 0 0;
  font-size: 12px;
}
input {
  position: relative;
  appearance: none;
  display: block;
  height: 24px;
  width: 100%;
  margin: 0;
  background: transparent;
}
input::-webkit-slider-thumb {
  appearance: none;
  width: 19px;
  height: 19px;
  border-radius: 50%;
  background: var(--blue);
  border: 4px solid var(--card);
  box-shadow: 0 1px 5px #13294344;
  transition: border-width 0.15s;
}
input:hover::-webkit-slider-thumb {
  border-width: 3px;
}
</style>
