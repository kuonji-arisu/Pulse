import { test } from "node:test";
import assert from "node:assert/strict";
import { build } from "vite";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const chrome =
  process.env.CHROME_PATH ||
  "C:/Program Files/Google/Chrome/Application/chrome.exe";
for (const feature of ["dpi", "lighting"])
  test(
    feature + " control handles edits through simulated IPC",
    {
      skip:
        !existsSync(chrome) &&
        !process.env.CI &&
        "Set CHROME_PATH to run the browser test",
    },
    async (t) => {
      const builds = await build({
        logLevel: "error",
        define: { "process.env.NODE_ENV": '"production"' },
        build: {
          write: false,
          lib: {
            entry: "tests/" + feature + ".browser.mjs",
            formats: ["iife"],
            name: "ControlTest",
          },
        },
      });
      const code = builds[0].output.find((c) => c.type === "chunk").code;
      const dir = mkdtempSync(join(tmpdir(), "pulse-" + feature + "-"));
      t.after(() =>
        rmSync(dir, { recursive: true, force: true, maxRetries: 5 }),
      );
      const page = join(dir, "index.html");
      writeFileSync(join(dir, "test.js"), code);
      writeFileSync(
        page,
        `<!doctype html><meta charset="utf-8"><div id="app"></div><pre id="result"></pre>
 <script>window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:"main"}}}</script>
 <script src="test.js"></script>`,
      );
      const html = execFileSync(
        chrome,
        [
          "--headless",
          "--disable-gpu",
          "--no-first-run",
          "--disable-background-networking",
          "--user-data-dir=" + join(dir, "profile"),
          "--virtual-time-budget=3000",
          "--dump-dom",
          pathToFileURL(page).href,
        ],
        {
          windowsHide: true,
          timeout: 20000,
          stdio: ["ignore", "pipe", "ignore"],
          encoding: "utf8",
        },
      );
      assert.match(html, /<pre id="result">pass<\/pre>/);
    },
  );
