import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "vite";
import { createPinia } from "pinia";
import { createSSRApp } from "vue";
import { renderToString } from "vue/server-renderer";

let server, store, home, details;
const snapshot = {
  version: 1,
  devices: [],
  discovery: "ready",
  failedAlerts: [],
  writeWarning: null,
};
const device = {
  id: "a",
  model: "demo",
  name: "Demo",
  kind: "mouse",
  manufacturer: "Demo",
  capabilities: [{ kind: "battery", read: true, charging: "supported" }],
  pollSeconds: null,
  freshnessSeconds: 90,
  connection: "reporting",
  link: "2.4 GHz",
  samples: {
    level: { value: 10, time: 1 },
    charging: null,
    dpi: null,
    pollingRate: null,
  },
};
before(async () => {
  server = await createServer({
    ssr: { noExternal: ["@tauri-apps/api"] },
    server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true },
    plugins: [
      {
        name: "mock-panel-ipc",
        enforce: "pre",
        resolveId(id) {
          if (id.startsWith("@tauri-apps/api/")) return "\0" + id;
        },
        load(id) {
          if (id.startsWith("\0@tauri-apps/api/"))
            return `
 export const invoke=(...args)=>globalThis.testInvoke(...args);
 export const listen=()=>{};
 export const getCurrentWindow=()=>({isAlwaysOnTop:async()=>false,setAlwaysOnTop:async()=>{throw Error("pin")}});`;
        },
      },
    ],
  });
  globalThis.testInvoke = async () => ({ enabled: true, threshold: 15 });
  const pinia = createPinia();
  store = (await server.ssrLoadModule("/src/store.ts")).usePanelStore(pinia);
  const { router } = await server.ssrLoadModule("/src/router.ts");
  const render = async (name) => {
    const view = (await server.ssrLoadModule("/src/pages/" + name + ".vue"))
      .default;
    return () =>
      renderToString(createSSRApp(view, { id: "a" }).use(pinia).use(router));
  };
  home = await render("Home");
  details = await render("DeviceDetails");
});
after(async () => {
  store?.pause();
  delete globalThis.testInvoke;
  await server?.close();
});
test("initial scan, empty list and failed discovery have distinct views", async () => {
  assert.match(await home(), /正在检测设备/);
  store.apply(snapshot);
  assert.match(await home(), /未检测到支持/);
  store.apply({ ...snapshot, discovery: "failed", devices: [device] });
  const html = await home();
  assert.match(html, /自动重试/);
  assert.match(html, /Demo/);
  assert.doesNotMatch(html, /未检测到支持/);
});
test("unconfirmed edits survive a new panel without assigning the warning to a device", async (t) => {
  const pending = { ...snapshot, writeWarning: 5 };
  globalThis.testInvoke = async () => pending;
  await store.load();
  assert.match(await home(), /原设备/);
  const ack = t.mock.fn(async () => {});
  globalThis.testInvoke = ack;
  await store.acknowledgeWrite();
  assert.deepEqual(ack.mock.calls[0].arguments, [
    "acknowledge_write",
    { id: 5 },
  ]);
  store.apply(snapshot);
  assert.doesNotMatch(await home(), /原设备/);
});
test("details keep last samples and explain recovery", async () => {
  for (const [connection, reason] of Object.entries({
    waiting: "尚未收到",
    reporting: "电量已过期",
    busy: "无法访问",
    timeout: "未响应",
    reconnecting: "自动重连",
  })) {
    const samples =
      connection === "waiting"
        ? { ...device.samples, level: null }
        : device.samples;
    store.apply({
      ...snapshot,
      devices: [{ ...device, connection, samples }],
      failedAlerts: ["a"],
    });
    const html = await details();
    assert.match(html, new RegExp(reason));
    assert.match(html, /提醒发送失败/);
    if (connection !== "waiting") assert.match(html, /2.4 GHz/);
  }
  store.apply(snapshot);
  assert.match(await details(), /已断开/);
  assert.doesNotMatch(await home(), /提醒发送失败/);
});
test("IPC failures preserve state and clear on recovery", async (t) => {
  t.mock.method(console, "error", () => {});
  store.apply({ ...snapshot, devices: [device] });
  globalThis.testInvoke = async () => {
    throw "internal text";
  };
  await store.load();
  assert.equal(store.loadError, true);
  assert.equal(store.statuses.length, 1);
  await store.togglePin();
  assert.equal(store.pinned, false);
  assert.match(store.panelError, /置顶操作失败/);
  await store.syncPreferences({ enabled: false, threshold: 50 });
  assert.equal(store.preferences.threshold, 15);
  assert.doesNotMatch(store.error, /internal text/);
  for (const [error, message] of [
    ["busy", /服务忙/],
    ["timeout", /超时/],
    ["serviceUnavailable", /重启/],
    ["internal text", /检测失败/],
  ]) {
    globalThis.testInvoke = async () => {
      throw error;
    };
    await store.refresh();
    assert.equal(store.refreshing, false);
    assert.match(store.refreshMessage, message);
  }
  globalThis.testInvoke = async () => snapshot;
  await store.refresh();
  assert.equal(store.loadError, false);
  assert.equal(store.refreshMessage, "检测完成");
});
test("unreadable preferences link to settings and a successful retry clears the warning", async (t) => {
  t.mock.method(console, "error", () => {});
  store.preferences = undefined;
  globalThis.testInvoke = async () => {
    throw "preferencesRead";
  };
  await store.syncPreferences();
  assert.match(await home(), /查看设置/);
  globalThis.testInvoke = async () => ({ enabled: true, threshold: 15 });
  await store.syncPreferences();
  assert.doesNotMatch(await home(), /查看设置/);
});
test("a late snapshot cannot replace a newer event", async () => {
  let finish;
  globalThis.testInvoke = () =>
    new Promise((resolve) => {
      finish = resolve;
    });
  const waiting = store.load();
  store.apply({ ...snapshot, version: 2, devices: [device] });
  finish(snapshot);
  await waiting;
  assert.equal(store.statuses[0].device.id, "a");
});

test("reopening accepts the freshest complete state regardless of arrival order", async () => {
  const failed = {
    version: 3,
    discovery: "failed",
    failedAlerts: ["a"],
    devices: [device],
  };
  store.apply(failed);
  let finish;
  globalThis.testInvoke = () =>
    new Promise((resolve) => {
      finish = resolve;
    });
  const pending = store.load();
  const recovered = { ...snapshot, version: 4, devices: [device] };
  store.apply({
    ...recovered,
    version: 5,
    devices: [
      {
        ...device,
        samples: { ...device.samples, level: { value: 9, time: 2 } },
      },
    ],
  });
  finish(recovered);
  await pending;
  store.apply(failed);
  assert.equal(store.statuses[0].reading.level, 9);
  assert.equal(store.discovery, "ready");
  assert.deepEqual(store.failedAlerts, []);
  assert.doesNotMatch(await home(), /提醒发送失败|检测设备失败/);
});

test("only inspectable details offer explicit DPI reads", async () => {
  let calls = 0;
  globalThis.testInvoke = async () => {
    calls++;
  };
  for (const [inspect, connection, availableNow = true] of [
    [false, "reporting"],
    [true, "waiting"],
    [true, "reporting", false],
    [true, "reporting"],
  ]) {
    store.apply({
      ...snapshot,
      version: 10,
      devices: [
        {
          ...device,
          generation: 8,
          available: availableNow ? ["inspectStages"] : [],
          edits: { dpi: 1 },
          connection,
          capabilities: [
            ...device.capabilities,
            {
              kind: "dpi",
              current: true,
              operations: inspect ? ["inspectStages"] : [],
            },
          ],
        },
      ],
    });
    assert.doesNotMatch(await home(), /读取档位/);
    assert.equal(
      (await details()).includes("读取档位"),
      inspect && availableNow && connection === "reporting",
    );
  }
  assert.equal(calls, 0);
});

test("keyboard lights appear only in details without an implicit query", async () => {
  let calls = 0;
  globalThis.testInvoke = async () => {
    calls++;
  };
  store.apply({
    ...snapshot,
    version: 11,
    devices: [
      {
        ...device,
        connection: "reporting",
        available: ["setLight"],
        edits: { lighting: 1 },
        capabilities: [
          ...device.capabilities,
          { kind: "lighting", operations: ["setLight"] },
        ],
        samples: {
          ...device.samples,
          lighting: {
            value: { profile: 0, backlight: 60, indicator: 0 },
            time: 1,
          },
        },
      },
    ],
  });
  assert.doesNotMatch(await home(), /键盘灯光/);
  const html = await details();
  assert.match(html, /仅背光灯开启/);
  assert.match(html, /aria-checked="true"/);
  assert.equal(calls, 0);
});
