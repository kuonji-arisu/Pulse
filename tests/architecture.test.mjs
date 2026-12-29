import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";

const root = new URL("../src-tauri/src/", import.meta.url);
function production(file) {
  return readFileSync(new URL(file, root), "utf8").split(
    /^#\[(?:cfg\(test\)|test)\]/m,
  )[0];
}

test("ordering, features and protocols stay independent of application and HID", () => {
  for (const dir of ["features", "protocols", "core"]) {
    for (const name of readdirSync(new URL(dir + "/", root)).filter((n) =>
      n.endsWith(".rs"),
    )) {
      const path = dir + "/" + name;
      assert.doesNotMatch(
        production(path),
        /\b(?:tauri|hidapi|session|monitor|adapters|alerts|settings)::/,
        path,
      );
    }
  }
});
test("scheduling and IPC dispatch remain independent of device features", () => {
  for (const file of ["session.rs", "acquisition.rs", "ipc.rs"]) {
    assert.doesNotMatch(
      production(file),
      /\b(?:dpi|nrf54|glw|vt3s_pro_v2|g87_v2)\b/i,
      file,
    );
  }
});
