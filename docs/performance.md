# Pulse Release measurements

## Method

Use PowerShell 7 in an interactive Windows session with two visible cards. The benchmark has a separate app identifier and starts and stops only its own executable. Close other monitors for an uncontended hardware run. Each cold sample exits the previous benchmark process. The script cycles panel visibility via the single-instance launcher and Windows UI Automation.

```powershell
pnpm tauri build --no-bundle --config scripts/benchmark.json
Copy-Item src-tauri/target/release/pulse.exe src-tauri/target/release/pulse-bench.exe
./scripts/benchmark.ps1 -Cold 5 -Warm 100 -Rebuild 3 -Cards 2
pnpm tauri build --no-bundle
```

The last build restores the normal identifier. Raw timings go to `src-tauri/target/timings.csv`. The clock starts before launching the executable. It stops when both cards are visible and enabled and the hide control exposes its invoke action. This approximates interactive readiness and includes process launch, IPC and UI Automation overhead. A passive device can still be waiting for telemetry. Warm runs reuse the WebView. Rebuild runs verify WebView exit after at least 34 seconds. Cold runs start a new application process with OS caches available.

Use the median and nearest-rank P95. With fewer than 20 samples P95 is the maximum, so repeat longer runs before enforcing a latency budget. Aim for 150 ms warm and 600 ms on rebuild. Full startup has no budget. Track 15 MiB of background private memory as an optimization goal.

## First baseline

Windows 11 build 26300, Ryzen 7 9700X, Rapoo VT3S Pro V2 and MCHOSE G87 V2 receivers. An existing Pulse instance remained running separately. All memory observations cover the benchmark process and its WebView2 descendants. Working sets can include shared pages. Samples are point measurements.

| Scenario | Samples | Median ms | P95 ms |
| --- | ---: | ---: | ---: |
| Warm | 100 | 44.5 | 49.4 |
| WebView rebuild | 3 | 290.1 | 320.0 |
| Full startup | 5 | 505.6 | 582.9 |

Private memory rose from 204.41 MiB with the panel open to 229.12 MiB after 100 warm cycles. The main process held 353 handles at each 25-cycle checkpoint. After hiding, three checks found zero WebView processes, 5.92–6.13 MiB private memory and 31.21–31.32 MiB working set. A 30-second idle sample registered 0 CPU seconds at the available resolution.

For a longer sample, hide the normal Release build, wait 35 seconds and run `./scripts/measure-idle.ps1 -Seconds 600`. A 30-second window misses some 180-second keyboard polling cycles. Further checks include sustained warm cycling, a 24-hour soak, idle without devices, sleep and rapid reconnects.

## Confirmation after cleanup

The final Release candidate repeated 100 warm cycles at 45.1 ms median and 58.4 ms P95. Five full starts measured 500.2 ms median and 667.0 ms P95. One rebuild took 293.8 ms. Private memory rose from 204.50 to 229.12 MiB while open and returned to 5.93 MiB with zero WebView descendants. The working set was 31.21 MiB after hiding. CPU time again showed no increase over 30 seconds. Both runs showed growth while the same WebView stayed alive. The tests do not establish whether this growth plateaus.

## Versioned snapshot regression

A separate Release run with the two receivers attached measured 1,000 warm opens. The median was 42.5 ms and P95 was 63.8 ms. The single cold and rebuild observations were 694.2 and 287.7 ms respectively.

| Checkpoint | Private MiB | Working set MiB | Main process handles |
| --- | ---: | ---: | ---: |
| Initial panel | 203.99 | 370.76 | 352 |
| 100 opens | 227.97 | 412.01 | 353 |
| 500 opens | 215.63 | 442.35 | 354 |
| 1,000 opens | 226.14 | 453.21 | 358 |
| Hidden for 34 seconds | 6.32 | 31.66 | 333 |

Private memory fell several times while the panel was still open. The working set continued to rise across the checkpoints. After eviction there were zero WebView descendants. The next 30 seconds consumed 0.015625 process CPU seconds. This sample is too short to characterize a full wireless polling cycle.

## Architecture comparison

The baseline was commit 335e2d2. Both runs used two 2.4 GHz receivers with the same harness and no other Pulse instance. Use -Cold 3 -Warm 50 -Rebuild 2 -Cards 2 -IdleSeconds 190 to include one 180-second keyboard interval. Each latency cell reports median / P95 in milliseconds.

| Run | Warm | WebView rebuild | Cold |
| --- | ---: | ---: | ---: |
| Baseline | 42.1 / 56.4 | 343.8 / 372.6 | 494.2 / 709.5 |
| Refactored | 46.5 / 95.0 | 296.5 / 303.9 | 517.2 / 647.7 |

After 190 seconds idle, private memory was 6.71 MiB before and 6.75 MiB after. Both had zero WebView descendants, 33.35 MiB working set, 340 handles and 28 threads. The measured main-process CPU deltas were 0.015625 and 0 seconds respectively. A zero delta is limited by timer resolution. These are short samples with two devices. They do not measure 24-hour stability or idle behavior with no receivers.

One subsequent cold run timed out before UI Automation detected an interactive two-card panel within 10 seconds. Its cause remains unknown. It is excluded from the completed-run latency statistics. The harness now reports the window title, card count and hide-control presence on timeout.

A repeat on the final build measured 43.3 / 49.2 ms warm (100), 311.7 / 315.8 ms on rebuild (2) and 495.4 / 528.1 ms cold (3). Both hidden checks had zero WebView processes and 5.79–6.00 MiB private memory. A separate 10-launch cold run completed at 498.5 / 547.7 ms. The higher first warm P95 did not recur. The small rebuild and cold samples cannot establish a performance improvement.
