type Operation = "inspectStages" | "selectStage" | "setDpi" | "setLight";
export interface Lighting {
  profile: number;
  backlight: number;
  indicator: number;
}
export type Capability =
  | {
      kind: "battery";
      read: boolean;
      charging: "unknown" | "unsupported" | "supported";
    }
  | { kind: "lighting"; operations: Operation[] }
  | { kind: "dpi"; current: boolean; operations: Operation[] };
type Sample<T> = { value: T; time: number };
const statuses = {
  waiting: "等待上报",
  busy: "设备忙",
  reconnecting: "正在重连",
  timeout: "等待响应",
};
export interface LiveState {
  id: string;
  connection: "reporting" | keyof typeof statuses;
  link: string;
  samples: {
    level: Sample<number> | null;
    charging: Sample<boolean> | null;
    lighting: Sample<Lighting> | null;
    dpi: Sample<number> | null;
    pollingRate: Sample<number> | null;
  };
}
export interface Reading {
  level: number | null;
  charging: boolean | null;
  link: string;
  dpi: number | null;
  time: number;
}

export interface Device {
  id: string;
  generation: number;
  available: Operation[];
  edits: { dpi: number | null; lighting: number | null };
  model: string;
  name: string;
  kind: string;
  manufacturer: string;
  capabilities: Capability[];
  pollSeconds: number | null;
  freshnessSeconds: number;
}
export type Snapshot = Array<Device & LiveState>;
export interface PanelSnapshot {
  version: number;
  devices: Snapshot;
  discovery: "starting" | "ready" | "failed";
  failedAlerts: string[];
  writeWarning: number | null;
}

export function deviceHint(
  connection: LiveState["connection"],
  passive: boolean,
  missing: boolean,
  stale: boolean,
) {
  switch (connection) {
    case "busy":
      return "暂时无法访问设备。请检查是否有其他程序正在使用，Pulse 会自动重试。";
    case "timeout":
      return "设备未响应，可能已休眠。唤醒后可刷新，也可等待自动重试。";
    case "reconnecting":
      return "连接中断，正在自动重连。请检查接收器或连接线。";
  }
  if (!missing && !stale) return "";
  const reason = stale ? "电量已过期，显示上次读数。" : "尚未收到电量。";
  return (
    reason +
    (passive ? "使用设备后等待新上报。" : "请等待下次查询，或返回首页刷新。")
  );
}

export interface DeviceStatus {
  hint: string;
  device: Device;
  lighting: Lighting | null;
  reading: Reading;
  age: string;
  stale: boolean;
  dpiStale: boolean;
  dpiAge: string | null;
  statusLabel: string;
  lowAlertEligible: boolean;
  reporting: boolean;
}
export function age(time: number, now: number) {
  if (!time) return "暂无读数";
  const elapsed = now - time;
  if (elapsed < 60) return "刚刚更新";
  if (elapsed < 3600) return Math.floor(elapsed / 60) + " 分钟前";
  return new Date(time * 1000).toLocaleString();
}
export function latestUpdate(snapshot: Snapshot, now: number) {
  return age(
    snapshot.reduce(
      (latest, { samples }) => Math.max(latest, samples.level?.time ?? 0),
      0,
    ),
    now,
  );
}
export function present(
  { samples, link, connection, ...device }: Snapshot[number],
  now: number,
): DeviceStatus {
  const expires = device.freshnessSeconds;
  const expired = (sample: Sample<unknown> | null) =>
    sample !== null && Math.abs(Math.floor(now) - sample.time) > expires;
  const battery = device.capabilities.find((c) => c.kind === "battery");
  const hasDpi = device.capabilities.some((c) => c.kind === "dpi" && c.current);
  const reading: Reading = {
    level: samples.level?.value ?? null,
    charging:
      battery?.charging !== "supported" || expired(samples.charging)
        ? null
        : (samples.charging?.value ?? null),
    dpi: hasDpi ? (samples.dpi?.value ?? null) : null,
    link,
    time: samples.level?.time ?? 0,
  };
  return {
    device,
    reading,
    age: age(reading.time, now),
    lighting: samples.lighting?.value ?? null,
    stale: expired(samples.level),
    hint: deviceHint(
      connection,
      device.pollSeconds === null,
      reading.level === null,
      expired(samples.level),
    ),
    statusLabel:
      connection !== "reporting"
        ? statuses[connection]
        : expired(samples.level)
          ? "上次读数"
          : reading.level === null
            ? "等待电量"
            : link,
    dpiAge: hasDpi ? age(samples.dpi?.time ?? 0, now) : null,
    lowAlertEligible:
      connection === "reporting" &&
      (battery?.charging === "unsupported" || reading.charging === false),
    dpiStale: hasDpi && expired(samples.dpi),
    reporting: connection === "reporting",
  };
}

export function can(device: Device, op: Operation) {
  return (
    device.capabilities.some(
      (c) => "operations" in c && c.operations.includes(op),
    ) && device.available.includes(op)
  );
}
