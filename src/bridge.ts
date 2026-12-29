import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { PanelSnapshot } from "./devices";

const messages = {
  busy: "设备服务忙，请稍后重试",
  conflict: "鼠标配置已变化，请重新读取档位。",
  io: "读取失败，请唤醒鼠标后重试。",
  invalid: "档位或 DPI 数值无效，请重新读取。",
  unconfirmed: "未能确认修改结果，请重新读取档位。",
  timeout: "检测超时，请重试",
  serviceUnavailable: "设备服务不可用，请重启 Pulse",
  unavailable: "设备当前不可用，请检查连接后重试。",
  scan: "检测失败，请重试",
  preferencesRead: "无法读取通知设置，提醒已暂停。请检查设置文件后重试。",
  preferencesSave: "未能保存设置，已保留原值。",
  threshold: "提醒阈值应在 1% 到 99% 之间。",
};
export function describeError(error: unknown, fallback: string) {
  console.error(error);
  return typeof error === "string" && Object.hasOwn(messages, error)
    ? messages[error as keyof typeof messages]
    : fallback;
}

export const panel = getCurrentWindow();
export const snapshot = () => invoke<PanelSnapshot>("snapshot");
export const acknowledgeWrite = (id: number) =>
  invoke<void>("acknowledge_write", { id });
export const refresh = () => invoke<void>("refresh");
export interface DpiSettings {
  dpiRevision: number;
  revision: string;
  active: number;
  stages: number[];
  split: boolean;
  max: number;
}
export type DpiAction =
  | { kind: "inspect" }
  | { kind: "select"; index: number; revision: string }
  | { kind: "set"; value: number; revision: string };
export async function dpi(id: string, generation: number, action: DpiAction) {
  const result = await invoke<{ kind: "dpi"; data: DpiSettings }>(
    "device_command",
    { id, generation, command: { kind: "dpi", action } },
  );
  return result.data;
}
export interface Preferences {
  enabled: boolean;
  threshold: number;
}
export const preferences = (next: Preferences | null = null) =>
  invoke<Preferences>("preferences", { next });
export const onDevices = (apply: (snapshot: PanelSnapshot) => void) =>
  listen<PanelSnapshot>("devices", (event) => apply(event.payload));
export const onOpened = (open: () => void) => listen("opened", open);
export const hidePanel = () => invoke<void>("hide");
