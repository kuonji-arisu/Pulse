# Architecture regression checks

Baseline: `335e2d2` on Windows. The Release suite passed 48 tests with two physical checks excluded. The frontend passed 17 tests including the headless editor. The two existing cards, detail pages and preferences are the visual baseline. Compare their rendering with the same inputs. Preserve the versioned snapshot envelope, per-field times, report 7 fixture, GLW request counts and nRF54 write bytes. Editor payloads may change in lockstep.

| Scenario | Required result |
| --- | --- |
| Scalar mouse and inspect-only mouse | No invented stages. Inspect permission grants no write. |
| Same-value switch and return during queueing or configuration read | Reject the old edit before any write, even when the fingerprint matches. |
| Two independent editors and a shared profile | Unrelated edits survive. Shared dependencies invalidate both. |
| Hybrid stream and query | One response reader, explicit triggers and no implicit page reads. |
| Two addresses on one receiver | Independent binding retirement and evidence. |
| Another model using an existing protocol | Reuse parsing, acquisition and status services. |
| ACK loss, partial writes, disconnect, stale replies | Preserve observations and warnings without retrying writes. |
| Hidden panel | Monitoring and alerts survive WebView eviction. |

Real hardware writes require a separate controlled run. Simulated devices are excluded from production registration.

## Evidence

- [Registry and IPC](../src-tauri/src/acceptance.rs) cover scalar readings, operation eligibility, two receiver addresses, unchanged values, profile changes and a second model reusing GLW with interleaved unsolicited packets.
- [Feature dependencies](../src-tauri/src/core/observation.rs) cover independent lighting zones and a shared profile. [Queue tests](../src-tauri/src/session/tests.rs) check lighting admission, readback, registry commit, snapshot and reply marks, reject requests submitted before reauthorization, and verify the GLW request sequence. The channel matrix rejects stream readers with shared command handlers. [Receiver tests](../src-tauri/src/protocols/nrf54/tests.rs) interrupt edits before and after X, including permission recovery. [Hybrid replay](../src-tauri/src/acceptance.rs) checks 56, 96 and 128 byte reports interleaved with query responses. See [G87 V2](g87-v2.md) for the subsequent physical test.
- [Protocol replay](../src-tauri/src/protocols/nrf54/tests.rs) checks exact bytes, mid-read changes, queued edits, partial writes and lost acknowledgements. [Command tests](../src-tauri/src/command.rs) compare serialized reply and snapshot marks.
- [Frontend checks](../tests/) cover card data, explicit reads, repeated edits, inspect-only permissions, late responses, both lighting reply and snapshot orders, binding changes, warnings after readback and dependency boundaries. [Release measurements](performance.md) use the same two cards for readiness.

## Physical checks

Both 2.4 GHz receivers passed read-only checks. The VT3S Pro V2 reported 25% and 800 DPI. An explicit inspection returned seven stages with index 1 active. The G87 V2 returned 100%. No physical setting changed. USB cable, Bluetooth, physical unplug during a write and multi-device receiver routing were outside this run.
