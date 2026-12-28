<template>
  <section class="surface scroll"><slot /></section>
</template>
<style scoped>
section {
  flex: 1;
  margin-bottom: var(--gutter);
  padding: 20px;
  animation: enter 0.18s ease-out;
}
@keyframes enter {
  from {
    opacity: 0.6;
  }
}
</style>
