import { test } from "node:test";
import assert from "node:assert/strict";
import { age, latestUpdate, present } from "../src/devices.ts";
const report = {
  id: "mouse-1",
  model: "demo",
  name: "Demo",
  kind: "mouse",
  manufacturer: "Demo",
  pollSeconds: null,
  freshnessSeconds: 90,
  connection: "reporting",
  link: "USB",
  capabilities: [
    { kind: "battery", read: true, charging: "supported" },
    { kind: "dpi", current: true, operations: [] },
  ],
  samples: {
    level: { time: 1000, value: 0 },
    charging: { time: 1000, value: false },
    dpi: null,
    pollingRate: null,
  },
};
test("missing telemetry is distinct from an empty battery", () => {
  const missing = present(
    { ...report, samples: { ...report.samples, level: null } },
    3000,
  );
  assert.equal(missing.age, "暂无读数");
  assert.equal(missing.stale, false);
  assert.equal(present(report, 1001).reading.level, 0);
});
test("freshness follows sampling mode rather than list position", () => {
  assert.equal(present(report, 1090).stale, false);
  assert.equal(present(report, 1091).stale, true);
  assert.equal(
    present({ ...report, pollSeconds: 30, freshnessSeconds: 60 }, 1061).stale,
    true,
  );
  assert.equal(
    present({ ...report, pollSeconds: 180, freshnessSeconds: 210 }, 1091).stale,
    false,
  );
  assert.equal(
    present({ ...report, pollSeconds: 180, freshnessSeconds: 210 }, 1211).stale,
    true,
  );
  assert.equal(age(1000, 1060), "1 分钟前");
});
test("reordered duplicate models and read-only devices retain identity", () => {
  const reports = [
    { ...report, id: "mouse-2" },
    report,
    { ...report, id: "other", kind: "other" },
  ];
  const cards = reports.map((r) => present(r, 1000));
  assert.deepEqual(
    cards.map((c) => c.device.id),
    ["mouse-2", "mouse-1", "other"],
  );
  assert.equal(cards[2].device.kind, "other");
});

test("footer reflects the newest actual sample, including when other devices have no data", () => {
  const pending = {
    ...report,
    samples: { ...report.samples, level: null },
  };
  assert.equal(latestUpdate([], 1200), "暂无读数");
  assert.equal(latestUpdate([pending], 1200), "暂无读数");
  assert.equal(latestUpdate([report, pending], 1200), "3 分钟前");
  const recent = {
    ...report,
    samples: { ...report.samples, level: { time: 1190, value: 0 } },
  };
  assert.equal(latestUpdate([recent, report], 1200), "刚刚更新");
});

test("T11 DPI updates preserve expired battery and independent charging freshness", () => {
  const next = {
    ...report,
    samples: { ...report.samples, dpi: { value: 800, time: 1200 } },
  };
  const status = present(next, 1201);
  assert.equal(status.dpiStale, false);
  assert.equal(status.dpiAge, "刚刚更新");
  assert.equal(status.age, "3 分钟前");
  assert.equal(status.stale, true);
  assert.equal(status.reading.time, 1000);
  assert.equal(status.reading.charging, null);
  assert.equal(status.reading.dpi, 800);
});
test("charging support and DPI visibility follow the active profile", () => {
  for (const charging of ["unknown", "unsupported", "supported"]) {
    const card = present(
      {
        ...report,
        capabilities: [{ kind: "battery", read: true, charging }],
        samples: {
          ...report.samples,
          charging: null,
          dpi: { value: 800, time: 1000 },
        },
      },
      1001,
    );
    assert.equal(card.lowAlertEligible, charging === "unsupported");
    assert.equal(card.dpiAge, null);
    assert.equal(card.reading.dpi, null);
  }
});
test("freshness comes from the active profile with second precision", () => {
  const custom = { ...report, freshnessSeconds: 17 };
  assert.equal(present(custom, 1017.9).stale, false);
  assert.equal(present(custom, 1018).stale, true);
});

test("T12 maps wire samples to the original card values", () => {
  const mouse = present(
    {
      ...report,
      link: "2.4 GHz",
      samples: {
        ...report.samples,
        level: { value: 48, time: 1000 },
        dpi: { value: 800, time: 1000 },
      },
    },
    1001,
  );
  assert.deepEqual(mouse.reading, {
    level: 48,
    link: "2.4 GHz",
    dpi: 800,
    charging: false,
    time: 1000,
  });
  const keyboard = {
    ...report,
    kind: "keyboard",
    pollSeconds: 30,
    freshnessSeconds: 60,
    samples: {
      ...report.samples,
      level: { value: 100, time: 1000 },
      charging: { value: true, time: 1000 },
    },
  };
  assert.deepEqual(present(keyboard, 1001).reading, {
    level: 100,
    link: "USB",
    dpi: null,
    charging: true,
    time: 1000,
  });
  const timeout = present({ ...keyboard, connection: "timeout" }, 1002);
  assert.equal(timeout.reporting, false);
  assert.equal(timeout.reading.level, 100);
  assert.equal(timeout.statusLabel, "等待响应");
  assert.equal(timeout.reading.link, "USB");
});
