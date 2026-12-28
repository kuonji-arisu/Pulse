import { createApp, h, nextTick, ref } from "vue";
import DpiControl from "../src/components/DpiControl.vue";

const current = ref(800);
const generation = ref(1);
const calls = [];
let settings = {
  revision: "r",
  active: 1,
  stages: [400, 800, 1200, 1600],
  max: 60000,
  split: false,
};
let onCommand;
window.__TAURI_INTERNALS__.invoke = async (name, args) => {
  if (
    name !== "device_command" ||
    args.command.kind !== "dpi" ||
    args.generation !== generation.value
  )
    throw Error("Unexpected IPC");
  const { action } = args.command;
  calls.push(action.kind);
  if (onCommand) await onCommand();
  if (action.kind === "select")
    settings = { ...settings, active: action.index };
  return { kind: "dpi", data: settings };
};
function check(ok, label) {
  if (!ok) throw Error(label);
}
const tick = () => new Promise((resolve) => setTimeout(resolve, 1));
const get = (s) => document.querySelector(s);
async function choose(i) {
  const select = get("select");
  select.selectedIndex = i;
  // Chromium can flush the form between the native input and change events.
  for (const type of ["input", "change"]) {
    select.dispatchEvent(new Event(type, { bubbles: true }));
    await nextTick();
  }
  check(
    select.selectedIndex === i && !get(".apply").disabled,
    "selection reverted",
  );
  get(".apply").click();
  await tick();
}
async function run() {
  createApp({
    render: () =>
      h(DpiControl, {
        key: generation.value,
        device: { id: "test", generation: generation.value },
        current: current.value,
      }),
  }).mount("#app");
  check(calls.length === 0, "automatic read");
  get(".read").click();
  await tick();
  for (const i of [2, 3, 0, 1]) {
    await choose(i);
    current.value = settings.stages[i];
    await nextTick();
    check(Number(get("input").value) === current.value, "wrong stage");
  }
  check(
    calls.join() === "inspect,select,select,select,select",
    "unexpected writes",
  );
  for (const invalid of ["", "0", "1.5", "60001"]) {
    get("input").value = invalid;
    get("input").dispatchEvent(new Event("input", { bubbles: true }));
    await nextTick();
    check(get(".apply").disabled, "invalid value");
  }
  let finish;
  onCommand = () => new Promise((resolve) => (finish = resolve));
  await choose(2);
  current.value = 1200;
  await nextTick();
  current.value = 1600;
  await nextTick();
  finish();
  await tick();
  check(
    !get("select") && !get("input") && get('[role="status"]'),
    "stale response restored",
  );
  onCommand = undefined;
  get(".read").click();
  await tick();
  onCommand = async () => {
    throw "unconfirmed";
  };
  get("input").value = "900";
  get("input").dispatchEvent(new Event("input", { bubbles: true }));
  await nextTick();
  get(".apply").click();
  await tick();
  check(calls.at(-1) === "set" && !get("input"), "failed write");
  onCommand = undefined;
  get(".read").click();
  await tick();
  check(get("input"), "read after failure");
  generation.value++;
  await nextTick();
  check(!get("input") && calls.at(-1) === "inspect", "old session retained");
}
run().then(
  () => (get("#result").textContent = "pass"),
  (e) => (get("#result").textContent = String(e)),
);
