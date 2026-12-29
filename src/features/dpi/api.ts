import { deviceCommand, describeError } from "../../bridge";
const messages = {
  conflict: "鼠标配置已变化，请重新读取档位。",
  io: "读取失败，请唤醒鼠标后重试。",
  invalid: "档位或 DPI 数值无效，请重新读取。",
  unconfirmed: "未能确认修改结果，请重新读取档位。",
};
export function dpiError(error: unknown) {
  return typeof error === "string" && Object.hasOwn(messages, error)
    ? messages[error as keyof typeof messages]
    : describeError(error, "无法确认当前 DPI，请重新读取。");
}
interface EditBase {
  changedSeq: number;
  configToken: string;
}
export interface DpiSettings {
  base: EditBase;
  active: number;
  stages: number[];
  split: boolean;
  max: number;
}
export type DpiAction =
  | { kind: "inspect" }
  | { kind: "select"; index: number; base: EditBase }
  | { kind: "set"; value: number; base: EditBase };
export async function dpi(id: string, generation: number, action: DpiAction) {
  const result = await deviceCommand<{ kind: "dpi"; data: DpiSettings }>(
    id,
    generation,
    { kind: "dpi", action },
  );
  if (result.kind !== "dpi") throw Error("Unexpected device response");
  return result.data;
}
