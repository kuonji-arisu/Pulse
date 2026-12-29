import { createApp, h, ref, nextTick } from "vue";
import Control from "../src/features/lighting/LightingControl.vue";
const changedSeq = ref(1);
const calls = [];
const generation = ref(2);
let finish, fail;
window.__TAURI_INTERNALS__.invoke = (name, args) => {
  calls.push([name, args]);
  return new Promise((resolve, reject) => {
    fail = reject;
    finish = resolve;
  });
};
function check(ok, msg) {
  if (!ok) throw Error(msg);
}
async function run() {
  createApp({
    render: () =>
      h(Control, {
        device: {
          id: "kb",
          generation: generation.value,
          edits: { lighting: changedSeq.value },
        },
        lighting: {
          backlight: changedSeq.value === 2 ? 50 : 0,
          indicator: changedSeq.value === 2 ? 50 : 0,
        },
      }),
  }).mount("#app");
  const btn = document.querySelector("[role=switch]");
  check(!calls.length, "implicit read");
  const checked = () => btn.getAttribute("aria-checked") === "true";
  const confirm = (seq, on) =>
    finish({
      kind: "light",
      data: {
        profile: 0,
        changedSeq: seq,
        backlight: on ? 65 : 0,
        indicator: on ? 30 : 0,
      },
    });
  const settle = () => new Promise((r) => setTimeout(r, 0));
  async function click(enabled, seq) {
    const count = calls.length;
    btn.click();
    btn.click();
    await nextTick();
    check(btn.disabled && calls.length === count + 1, "duplicate write");
    const [name, { id, generation: binding, command }] = calls.at(-1);
    check(
      name === "device_command" &&
        id === "kb" &&
        binding === generation.value &&
        command.kind === "setLight" &&
        command.action.enabled === enabled &&
        command.action.changedSeq === seq,
      "wrong command for mark " + seq,
    );
  }
  await click(true, 1);
  confirm(2, true);
  await settle();
  check(checked(), "reply ahead of snapshot");
  await click(false, 2);
  changedSeq.value = 2;
  await nextTick();
  changedSeq.value = 3;
  await nextTick();
  confirm(3, false);
  await settle();
  check(!checked(), "snapshot ahead of reply");
  await click(true, 3);
  changedSeq.value = 5;
  await nextTick();
  confirm(4, true);
  await settle();
  check(!checked(), "late reply");
  await click(true, 5);
  fail("unconfirmed");
  await settle();
  changedSeq.value = 6;
  await nextTick();
  check(
    document.body.textContent.includes("未能确认"),
    "readback cleared warning",
  );
  await click(true, 6);
  generation.value++;
  changedSeq.value = 1;
  await nextTick();
  confirm(7, true);
  await settle();
  check(!checked() && !btn.disabled, "reply crossed bindings");
}
run().then(
  () => (document.querySelector("#result").textContent = "pass"),
  (e) => (document.querySelector("#result").textContent = String(e)),
);
