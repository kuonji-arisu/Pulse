# Rapoo VT3S Pro V2

The [AHUB China device manifest](https://hid.rapoo.cn/AHUB_WEB/dist/assets/js/index-BIqkPQBI.js) lists vendor 9390 (0x24AE), products 5286 (0x14A6 receiver) and 18086 (0x46A6 cable), and protocol VT_nrf54L. The receiver has been tested with Pulse. The wired path remains unverified. The legacy model key `rapoo-v3-pro` is part of existing device IDs.

Pulse listens on usage page 0xFF00, usage 2. The [parser](../src-tauri/src/protocols/status07.rs) validates the 19-byte report. Offsets include the report ID. The [replay fixture](../src-tauri/src/acceptance.rs) contains the following values.

| Offset | Example | Pulse interpretation |
| --- | --- | --- |
| 0 | 07 | Report ID |
| 1 | 40 | Low nibble 0 indicates the receiver |
| 3–4 | 20 03 | X sensitivity, 800 DPI, little endian |
| 7 | 01 | Discharging. 02 indicates charging |
| 8 | 30 | 48 percent |

The supplied AHUB analysis also reports Y sensitivity of 800 DPI, DPI stage 1, profile 0, scan code 6, report rate code 130, sensor mode 5, wireless flag 1, signal code 64 and mouse PID 0x46A6 for this sample. These are research notes. Pulse does not decode the extra fields or infer rates in Hz from those codes.

No dedicated battery request has been verified for this model. Refresh rescans and leaves the listener running. Whether reading configuration shortens the wait for a status report remains untested.
