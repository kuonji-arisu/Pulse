import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { PanelSnapshot } from "./devices";

const messages = {
  busy: "设备服务忙，请稍后重试",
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
export function deviceCommand<T>(
  id: string,
  generation: number,
  command: unknown,
) {
  return invoke<T>("device_command", { id, generation, command });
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
