import { createApp, h, ref, nextTick } from "vue";
import Control from "../src/features/lighting/LightingControl.vue";
const changedSeq = ref(1);
const calls = [];
let finish;
window.__TAURI_INTERNALS__.invoke = (name, args) => {
  calls.push([name, args]);
  return new Promise((resolve) => {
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
          generation: 2,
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
  for (const enabled of [true, false]) {
    check(btn.getAttribute("aria-checked") === String(!enabled), "wrong state");
    btn.click();
    btn.click();
    await nextTick();
    check(
      btn.disabled && calls.length === changedSeq.value,
      "duplicate write: " + calls.length + " busy: " + btn.disabled,
    );
    const [name, { id, generation, command }] = calls.at(-1);
    check(
      name === "device_command" &&
        id === "kb" &&
        generation === 2 &&
        command.kind === "setLight" &&
        command.action.enabled === enabled &&
        command.action.changedSeq === changedSeq.value,
      "wrong command",
    );
    changedSeq.value++;
    finish();
    await new Promise((r) => setTimeout(r, 1));
    check(
      btn.getAttribute("aria-checked") === String(enabled),
      "missing readback",
    );
  }
  window.__TAURI_INTERNALS__.invoke = async () => {
    throw "unconfirmed";
  };
  btn.click();
  await new Promise((r) => setTimeout(r, 1));
  check(
    btn.getAttribute("aria-checked") === "false" &&
      document.body.textContent.includes("未能确认"),
    "unverified change",
  );
}
run().then(
  () => (document.querySelector("#result").textContent = "pass"),
  (e) => (document.querySelector("#result").textContent = String(e)),
);
