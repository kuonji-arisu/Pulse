# Rapoo VT3S Pro V2

The [AHUB China device manifest](https://hid.rapoo.cn/AHUB_WEB/dist/assets/js/index-BIqkPQBI.js) lists vendor 9390 (0x24AE), products 5286 (0x14A6 receiver) and 18086 (0x46A6 cable), and protocol VT_nrf54L. The receiver has been tested with Pulse. The wired path remains unverified. The legacy model key `rapoo-v3-pro` is part of existing device IDs.

Pulse listens on usage page 0xFF00, usage 2. The [parser](../src-tauri/src/protocols/status07.rs) validates the 19-byte report. Offsets include the report ID. The [replay fixture](../src-tauri/src/acceptance.rs) contains the following values.

| Offset | Example | Pulse interpretation |
| --- | --- | --- |
| 0 | 07 | Report ID |
| 1 | 40 | Low nibble 0 indicates the receiver |
| 2 | 01 | Active stage index 1 |
| 3–4 | 20 03 | X sensitivity, 800 DPI, little endian |
| 5–6 | 20 03 | Y sensitivity, 800 DPI, little endian |
| 7 | 01 | Discharging. 02 indicates charging |
| 8 | 30 | 48 percent |
| 12 | 00 | Active profile index 0 |

Pulse uses the profile, stage and both axes to check for concurrent edits. The panel displays X sensitivity. Offline replay through AHUB's report 7 parser also returned scan code 6, report rate code 130, sensor mode 5, wireless flag 1, signal code 64 and mouse PID 0x46A6. Pulse does not infer rates in Hz from those codes.

No dedicated battery request has been verified for this model. Refresh rescans and leaves the listener running. Whether reading configuration shortens the wait for a status report remains untested.

## DPI protocol evidence

The [AHUB bundle](https://hid.rapoo.cn/AHUB_WEB/dist/assets/js/index-BIqkPQBI.js) (SHA-256 `8e250f03e8f1b9035fb5aebd8e6516db6832fe2a8c3acf7606ae7b64304f07f6`) registers `Gk` for `VT_nrf54L`. Its DPI feature is `Zx`. The manifest advertises 1–60,000 DPI in steps of 1. Firmware limits remain untested.

AHUB reads the active profile at 0x010C. For profile index p (0–7), the base address is `0x0600 + p * 0x0400`. Validate indices before address resolution. AHUB's address helper can silently fall back to profile zero.

| Profile offset | Field |
| --- | --- |
| 0x288 + 2 × i | Stage i X DPI, little-endian u16 |
| 0x296 | Enabled stage count minus one |
| 0x298 | Selected stage index, one byte |
| 0x2C8 + 2 × i | Stage i Y DPI, little-endian u16 |

There are seven slots (i = 0–6). Select only enabled stages. `setDeviceGear` changes the selected index. `setDeviceDPI` writes one axis of one slot via the EEPROM command. Avoid the bulk setter, which also rewrites the enabled count.

AHUB sends output report 6 with a link byte (0xA5 receiver, 0xFF cable), opcode (0xA4 read, 0xA5 write), data length and address, followed by data for writes. Writes pad the address to four little-endian bytes. Feature report 8 returns status at SDK payload offset 0 (2 busy, 1 success) and read data at offset 4. Busy responses trigger another feature read. Report IDs are separate in WebHID. Verify native report framing before enabling writes.

**Offline simulation.** The bundle's DPI methods and request loop ran against a serialized in-memory HID mock for both link bytes, eight profiles and seven slots. Checks covered stage selection, per-axis encoding at 1, 800, 1600 and 60000 DPI, readback, busy then success, five busy responses and a rejected Y write. With X accepted and Y rejected, the mock retained 1600 × 800 DPI. Read both axes back before confirming a combined edit.

## Windows receiver verification

On the 0x14A6 receiver, usage 2 only exposes report 7. Usage 14 accepts a 33-byte output report including ID 6. Usage 15 accepts feature request 8 and returns 33 bytes with the ACK at offset 0 and data at offset 4. All three collections must share a Windows container ID.

The physical test read profile 0 and stage index 1, changed both values from 800 to 810, read back 810 on both axes, restored 800 and compared all seven enabled stages with the original configuration. One write reported an I/O error despite successful readback. The final session read confirmed 400, 800, 1200, 1600, 3200, 6400 and 40000 DPI with stage index 1 active.

Stage selection has simulation coverage only. Cable and Bluetooth writes, persistence across power cycles and report timing remain unverified.

## DPI consistency requirements

The configuration token covers the profile, active stage and enabled X/Y pairs. The edit base also carries the last change sequence of the active reading. Reject a mismatched sequence at dequeue or before authorizing the first write. A switch and return is observable only if a report or verified read captures the intermediate state.

Recheck the profile and active stage immediately before the first write. Two stages can share the same DPI. A battery change or a repeat of the same profile, stage and sensitivity leaves the edit valid. A stage or profile change requires a conflict check even when sensitivity is unchanged. After a stage selection, a report matching the requested stage in the same profile is expected. Report 7 alone cannot verify all enabled stages.

The receiver writes X and Y independently. A physical button press can race the final check, and disconnecting after X can leave 810 × 800 DPI. Pulse cannot guarantee atomic updates. Do not retry or roll back blindly. If an ACK is lost, reuse a complete matching readback when no further write or conflict intervenes. If the result remains uncertain, warn the user to reread both axes before editing again.

If a matching final readback overlaps a report of the original or X-only state on the same profile and stage, allow one additional read under the original deadline. Never resend a write. A conflicting stage or profile report bypasses this retry. If a conflict remains, the session rejects the stale readback and reports the edit as unconfirmed.

If X loses its acknowledgement, retain its verified readback until Y passes the final write guard. An interrupted edit remains unconfirmed. Once Y is dispatched, only a subsequent readback can confirm the pair.
