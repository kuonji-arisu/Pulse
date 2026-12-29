# ATK F1 V2

Experimental read-only support for the ATK F1 2.0 series. Both USB and receiver paths await a Windows hardware check.

## Identification

[ATK HUB 3.2.38](https://bpcdn.atkgear.com/hub-v3/production/3.2.38/static/filter-D1n9PaaP.js) lists these products under VID 373B. PIDs are hexadecimal. The mouse model codes are decimal.

| Model | USB PID | CID, MID |
| --- | --- | --- |
| Extreme | 11E3 | 1, 7 |
| Ultimate | 11E4 | 1, 8 |
| Ultra Max | 11ED or 126E | 1, 12 or 1, 33 |
| Leviatán | 11F0 | 1, 13 |

The 8K dongle-L PIDs 11D9 and 1278 are shared. A matching receiver initially displays its own name. A valid battery reading without a recognized model uses the generic ATK 8K Mouse label. Changing the label never merges endpoints. A cable and a receiver may produce separate cards.

ATK HUB filters WebHID devices on FF04:0002. For native Windows HID, Pulse selects the FF02:0002 input/output collection following BatteryHub's [CompX driver](https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/main/src/drivers/compx.rs) and [additional device table](https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/main/src/drivers/compx_extra.rs). This collection choice needs confirmation on each variant.

## Acquisition

Report 08 occupies 17 bytes including the ID. The command is byte 1. Query bytes 2 through 15 are zero. The sum including the checksum is 55 hex modulo 256. Require a matching command, success status, zero address, valid payload length and checksum. Ignore echoes and unrelated frames.

- The receiver checks link status (03, byte 6) before asking for the paired model (10 hex, bytes 6 and 7) and power (04). Stop on a missing or offline status. A missing model reply does not prevent a battery read.
- USB only requests power. Byte 6 is percent and byte 7 indicates USB power. Treat 1 as charging for notification suppression. This cannot distinguish a full plugged-in battery from active charging.
- Query on connect, manual refresh and every 180 seconds on radio or 30 seconds on USB. Failures follow session backoff. Sleep and wake behavior remain unverified.

## Verification

The protocol tests replay public ME5 8K frames from BatteryHub. Synthetic F1 tests cover model selection, unrelated collections, an offline receiver, invalid data, alert suppression and deduplication. No F1 hardware capture was available.

On Windows, try the receiver and cable separately. Compare the displayed model, level and charging state with ATK HUB, closing each app before opening the other. Check sleep, wake, manual refresh and reconnect. For mismatches, record the variant, connection, VID/PID and usage page/usage. Omit serial numbers and full device paths.
