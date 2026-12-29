# Pulse architecture

Pulse is a Windows tray utility for peripheral status, notifications, and a few frequent adjustments. A device that only reports battery level is a complete integration. A model that needs a dedicated editor can add one without teaching every adapter about that editor.

This guide describes the current implementation and the decisions that should survive a refactor. [ADR 001](docs/ADR-001.md) records the original decision and acceptance cases. [AGENTS.md](AGENTS.md) lists the contributor rules.

## Stable boundaries

The contracts below are frozen for built-in integrations. Extend typed variants and model data as needed. Changes to ownership, ordering or recovery semantics require a reproducible case, a regression test and an update here. Rust and Vue ship together and can evolve their private wire format together.

## Dependency rules

- Identity, samples, patches and observation ordering are foundational types. They have no application, protocol or transport dependencies.
- A feature owns its data model, permissions, editing semantics and consistency rules. Simple samples, typed controls and independent editors can coexist without a common feature trait.
- Protocols own framing, validation and the order of exchanges. Adapters select protocols, declare supported operations and translate device data. Neither owns panel state.
- Sessions own workers, handles, cancellation, deadlines and ordered delivery. Feature dispatch belongs in typed contracts outside the scheduling loop. Registry selects bindings and commits state. Only application services manage IPC, preferences, alerts and warning lifetime.
- Vue depends on the wire contract. Application state and feature drafts have separate lifetimes.

## Ownership

Rust owns device state for the lifetime of the tray process. Vue owns presentation for the lifetime of a disposable panel. The coordinator is the sole writer of the device registry.

| Boundary | Owns | Entry points |
| --- | --- | --- |
| Discovery | HID enumeration, hotplug, worker replacement | [monitor.rs](src-tauri/src/monitor.rs), [hotplug.rs](src-tauri/src/hotplug.rs) |
| Session | Handles, serialized requests, reads, timeouts, retries and shutdown | [session.rs](src-tauri/src/session.rs) |
| Feature | Operation semantics, editing dependencies and typed state | [features](src-tauri/src/features/), [Vue editors](src/features/) |
| Protocol | Request bytes, decoding and report validation | [protocols](src-tauri/src/protocols/) |
| Adapter | Interface matching, sampling policy, supported operations and translation into device updates | [adapters](src-tauri/src/adapters/) |
| Device core | Logical identity, source selection, field samples and atomic commits | [core](src-tauri/src/core/) |
| Application | Alert policy, preferences, snapshot cache and tray lifecycle | [alerts.rs](src-tauri/src/alerts.rs), [settings.rs](src-tauri/src/settings.rs), [main.rs](src-tauri/src/main.rs), [panel.rs](src-tauri/src/panel.rs) |
| Presentation | IPC bindings, shared view state, navigation and interaction | [bridge.ts](src/bridge.ts), [store.ts](src/store.ts), [devices.ts](src/devices.ts), [pages](src/pages/) |

A mouse status report illustrates the boundary. One session reads the packet once. The protocol validates it. The adapter interprets the fields and produces one update containing battery level, charging state, DPI and link. The registry checks the binding and commits the update. Alerts and the panel consume the same committed result. Adding a DPI indicator costs no extra device query.

## Identity and concurrency

Identity answers two different questions. Which peripheral owns a preference? Which reader may consume a response?

| Term | Meaning |
| --- | --- |
| DeviceId | Logical key for a peripheral, its state and notification history |
| EndpointId | Current communication endpoint, derived from the HID path |
| Route | Endpoint plus optional protocol address |
| Binding | Route plus a generation assigned when the route is bound |
| Session | Exclusive owner of a communication resource shared by requests or devices |

### Identity policy

Only a verified peripheral identifier can associate multiple paths automatically. A receiver serial identifies the receiver. A slot can be reassigned. Matching model names or battery values provide no identity guarantee.

Both current adapters retain the previous model and path-hash key for direct interfaces. Changing ports or switching between wired and wireless connections can produce a new key. An unverified addressed peripheral gets a temporary key scoped to its binding. Never persist that key as proof of identity. Migrate preferences only after establishing an unambiguous mapping and preserve the old lookup path during migration.

For a verified device with multiple paths, the registry keeps samples separate per source. It selects a reporting source first, breaking ties by newest binding. The whole profile and all samples come from that source. Losing one path leaves any other path available. More complex per-field arbitration requires evidence from a real integration.

### Session policy

Group work by the resource that must serialize I/O. A receiver with a shared response channel needs one reader that dispatches replies by protocol address. A logical device can also have multiple paths. Capabilities never open handles or start polling loops.

Each binding gets a new generation. Validate it before accepting data, errors or detachments. Rebinding one address leaves sibling addresses intact. A replacement worker waits for the previous reader on the same endpoint to exit before opening it. This wait runs outside the coordinator. Retries inside the same worker keep the existing binding.

Each current integration uses a single-address HID session. The VT3S Pro V2 receiver exposes independent collections for telemetry, command output and responses. The session matches these collections by Windows container ID. This match identifies the receiver only. A real multi-device receiver still needs protocol-specific addressing and reply dispatch.

[Acquisition](src-tauri/src/acquisition.rs) combines optional stream and query parsers. An adapter declares connect, refresh and periodic triggers independently. A single reader recognizes query replies and forwards interleaved stream packets within the query budget. Each trigger runs one bounded query sequence. A failed query on a hybrid channel leaves its stream running. Explicit configuration reads use the command queue. Adapters declare the command channel. The G87 V2 serializes polls and commands on the same worker. The VT3S receiver uses independent HID collections. Adapter discovery rejects a stream paired with a shared command channel, including hybrid plans. A continuous reader currently handles only independent commands or monitoring alone.

### Device commands

Route explicit device actions through [DeviceCommand](src-tauri/src/command.rs). Add an enum variant, a typed response and adapter support when introducing a new operation. Reuse the coordinator events, session queue, deadlines and result handling. Allocate a worker per independent communication resource. Features sharing a response channel share its worker.

1. Vue submits a logical ID, binding generation and typed action. Opening, refreshing or closing a page never requests configuration.
2. The coordinator checks the active binding, reporting state, adapter availability and capability. The reader revokes each lost operation as it accepts a report, before enqueueing the event. Disconnect invalidates all grants. Request creation before coordinator enqueue and each new grant share one process-local order counter. Dispatch checks that the operation was granted before submission and takes a weak lease under the same lock. Retained operations keep their grants. The counter stays internal to authorization. Recovery requires a new request.
3. The worker checks a single deadline, including queue time, before each exchange and retry. Reject abandoned requests before the first write. After a write begins, finish verification within the same deadline while the binding remains valid. Never retry a write blindly. The deadline stops subsequent I/O. It cannot interrupt an OS call already blocked inside HIDAPI.
4. Return the operation result and any verified observation independently. Commit valid readback even on a mismatch. Discard observations from retired bindings. If a write may have happened without reliable confirmation, report an unconfirmed change and let the user reread the device.

### Edit ordering

| Identifier | Authority | Purpose |
| --- | --- | --- |
| Binding generation | Registry | Reject stale commands, samples and removals |
| Snapshot version | Publisher | Reject older IPC deliveries in Vue |
| Observation sequence | Binding clock | Order accepted batches against reads in flight |
| Changed sequence | Feature dependency | Invalidate drafts after a switch and return |
| Configuration token | Protocol | Compare the configuration read from hardware |

[Observation evidence](src-tauri/src/core/observation.rs) only serves concurrency checks. Hold the binding lock through comparison, sequence allocation, evidence update and event enqueue. The registry alone commits public state. Sample time describes freshness and cannot order two reports within one second.

[DPI](src-tauri/src/features/dpi.rs) accepts a scalar or an active profile, stage and axis pair. One observation supplies both the card value and the edit context. The [editor](src/features/dpi/) keeps the draft locally and sends the original `base` with every select or set. Reply `base.changedSeq` and snapshot `edits.dpi` refer to the same dependency. A later mark invalidates the editor in either delivery order. Equal reports leave the mark intact.

For lighting, display a confirmed reply and use its edit mark for the next toggle until an equal or newer snapshot arrives. Discard older confirmations. Scope pending state to the device ID and binding generation. Ordinary snapshots must preserve unconfirmed-write warnings.

Check identity, generation, permission and parameters at admission. At dequeue check lease, deadline, operation eligibility and edit base. Read the configuration and compare `configToken`. Recheck the active target and compare the change mark under the binding lock when authorizing the first write. Subsequent writes allow only protocol-specific intermediate states. Reconcile verified readback against intervening reports before delivery. A physical change and return with no observed intermediate state can escape detection. See [receiver limits](docs/vt3s-pro-v2.md).

### Command consistency requirements

1. **Order observations within a binding.** Compare the fields a command depends on at the point they were read. A late completion must never overwrite a newer conflicting report. Arrival order alone cannot identify the cause of a report. Ignore unrelated fields. Each relevant report advances the observation sequence, even when it repeats the initial value. An expected change after a write is compatible with that write but cannot confirm the entire edit.
2. **Preserve write uncertainty.** Reject a known conflict before the first write with `Conflict`. If the binding is lost before writing, return `Unavailable`. Once a write may have reached hardware, return `Unconfirmed` if verification is incomplete, even after retirement. Reject stale device data independently of the warning.
3. **Reuse verified readback.** A complete readback after the last write remains sufficient until another write or conflicting observation. Keep the last reliable observation even if a later exchange fails. Never present a pre-write sample as confirmation.

Rust must retain unresolved warnings in memory across panel destruction and session retirement. A warning belongs to the original operation. Associate it with a reconnected device only when identity is reliable. Otherwise keep it as an unassigned warning. Pulse groups unassigned write warnings in a single home notice until acknowledged or the process exits. Acknowledging an older notice cannot dismiss a newer one.

## Capabilities and state

Keep four questions independent.

| Question | Source of truth |
| --- | --- |
| What can the hardware do? | Verified model and protocol evidence. Unknown support stays unknown. |
| What has Pulse implemented? | The adapter's typed capability declarations for this connection |
| What is available now? | Active binding and session status |
| What did we last observe? | Independent timestamped samples |

Rust enums and TypeScript discriminated unions describe shared capabilities. Device category controls presentation. Manufacturer is display metadata. Reevaluate capabilities when a binding, configuration or adaptation changes. Ordinary telemetry reuses the profile.

The current capabilities are battery, DPI and [keyboard lighting](docs/g87-v2.md). Current DPI telemetry, stage inspection, stage selection and value editing are separate permissions. Intersect declared operations with runtime availability. Missing runtime evidence grants no access. The VT3S Pro V2 receiver supports DPI adjustment. Its wired profile remains read-only. Polling rate exists in the sample model for replay coverage. No adapter advertises a polling-rate control. The [ATK F1 V2 adapter](docs/atk-f1-v2.md) can refine a shared receiver’s display name from a model report. This label never changes identity, capabilities or authorization.

### Atomic updates

Each field stores an optional sample with a value and a Unix timestamp in seconds. Validate the binding, apply every field in one report, then publish the resulting changes and snapshot together.

| Patch | Sample after commit | Value event |
| --- | --- | --- |
| Omitted | Previous value and timestamp | None |
| Set, first observation | New sample | First |
| Set, same value | Same value with refreshed timestamp | None |
| Set, different value | New sample | Changed |
| Clear | No sample | Invalidated if a sample existed |

A timeout or malformed report cannot invalidate a valid sample. Zero percent is a measured value. Missing charging information stays unknown. A DPI-only packet cannot refresh battery age.

Rust sets `freshnessSeconds` on the active profile. Vue and the notification service use this window with whole Unix seconds. The current expiry window is 90 seconds for passive reports and the polling interval plus 30 seconds for queried devices. Each field uses its own timestamp. Expiry preserves history and never wakes hardware.

### Notifications

Evaluate the committed snapshot after observations, preference changes and at retry deadlines. An unchanged value can restore freshness without producing a change event. Require a reporting source, a fresh level at or below the threshold and enabled notifications. For charging support, unknown defers the alert, unsupported permits a level-only alert, and supported requires a fresh explicit false sample.

The coordinator serializes synchronous sends. Mark delivery only after Windows accepts the request. After failure, retry at most three times with delays of 30, 60 and 120 seconds. Use monotonic deadlines independent of the report rate and check current eligibility on every attempt. Exhaustion silences the rest of that low-battery episode. No retry performs hardware I/O.

Deduplicate by DeviceId. Rearm after recovery above the threshold or removal of the last path. Global preferences live in notifications.json under the application configuration directory. The current defaults are enabled and 15%. The threshold range is 1–99%. Read a legacy 100% as 99% in memory so a full charge can rearm alerts. Saving preferences schedules evaluation on the coordinator without querying devices. Per-device preference lookup is simulated in the identity tests. There is no per-device preferences UI or migration in this release.

Missing preferences use the defaults. Unreadable or invalid preferences suspend alerts and leave the file untouched. The settings page can retry the read. Failed saves preserve the last accepted value.

## Runtime and IPC

Discovery registers HID notifications before enumeration. It coalesces scans over 350 ms and preserves removal events across rapid reconnects. The fallback scan runs every 120 seconds, or every 10 seconds if registration fails. A bounded channel carries events to one coordinator.

| Integration | Normal acquisition | Manual refresh |
| --- | --- | --- |
| [Rapoo VT3S Pro V2](docs/vt3s-pro-v2.md) | Passive status reports | Rescan and wait for a report |
| G87 V2 over USB | Read active profile and GLW configuration every 30 seconds | Wake the polling worker |
| G87 V2 over 2.4 GHz | Read active profile and GLW configuration every 180 seconds | Wake the polling worker |

Manual refresh acknowledges enumeration and scheduling. It does not promise a new reading. The panel reads the Rust cache through the snapshot command. The snapshot command and devices event share a payload with devices (including profiles), discovery status and the IDs of devices with unsuccessful alert delivery. Starting, ready with no devices, and failed discovery are distinct. A failed scan keeps the previous list and retries after five seconds. A successful scan clears the warning even when the device list is unchanged. Each cache replacement receives an increasing version within the process. Vue rejects older snapshots regardless of whether they arrive by event or command. A change publishes immediately. Equal observations update the cache and schedule a single trailing publication at the end of the 30-second window. The coordinator waits for the earliest scan, notification retry or publication deadline.

After unanswered queries, retry after 10, 30, 60, 120 and then 180 seconds, capped at the normal interval. Success resets the backoff. A manual refresh can interrupt the wait.

The panel receives no telemetry pushes while hidden. After 30 seconds hidden, the application destroys the WebView. Reopening restores the view from the cache. Keep monitoring, notification decisions and hardware scheduling independent of this lifecycle. Keep the fixed panel size across routes and scroll long lists inside the panel.

## Extending Pulse

| Change | Where it belongs |
| --- | --- |
| Another model using an existing protocol | Add or extend an adapter and register its probe. Reuse the codec after validating real reports. |
| New report format | Add a protocol codec with valid and malformed fixtures. Let the adapter map decoded fields to patches. |
| New notification using existing samples | Add an application rule and preference. Reuse committed changes. |
| Model-specific behavior or editor | Keep its types and behavior local to the integration. Compose a dedicated Vue component when needed. |
| Shared capability | Define its semantics, operations, constraints, freshness and test cases. Update Rust and TypeScript together. |

Probe matching is first-match. Check VID, PID, usage page, usage and any necessary product evidence. Exclude ordinary input and firmware-update interfaces. Keep the UI independent of protocol selection. Rust describes business constraints and Vue chooses controls, layout and navigation.

### Deferred decisions

Keep direct HID access in the session until a second transport demonstrates a shared contract. Dynamic plugins, universal settings schemas and generated pages remain deferred. Reuse a common abstraction once actual integrations establish what they share.

## Verification

Run the checks relevant to the change from the repository root. The DPI and lighting interaction tests run in headless Chrome with simulated IPC. Set `CHROME_PATH` if Chrome is installed outside the default Windows location. CI requires this test.

```sh
pnpm test
pnpm exec prettier --check src tests
pnpm build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --release --all-targets --no-deps -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --release
```

| Coverage | Evidence |
| --- | --- |
| T01–T05 | Independent fields, invalidation, repeat samples and atomic alert decisions |
| T06–T10 | Late bindings, distinct identities, verified path changes, shared addresses and read-only support |
| T11–T12 | Independent freshness, report replay, query counts and compatibility with card values |

See [architecture checks](docs/architecture-verification.md), [Rust acceptance tests](src-tauri/src/acceptance.rs), [session tests](src-tauri/src/session/tests.rs) and [frontend tests](tests/devices.test.mjs). T07–T09 use simulated bindings and preference maps.

For a physical regression, run the separate [hardware check](README.md) with the affected devices connected. Record model, link, observed readings and query cadence. Compare initial load, manual refresh, disconnect, reconnect and reopening after WebView destruction. Check that route changes preserve the lower-right anchor without a white scrollbar corner. For resource measurements, include WebView descendants and report private memory separately from working set.
