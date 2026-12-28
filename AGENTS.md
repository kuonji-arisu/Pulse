# Pulse contributor rules

Use [ARCHITECTURE.md](ARCHITECTURE.md) for design decisions and verification.

- Keep the home panel focused on status. Device controls belong in device details. General settings are for Pulse preferences only.
- Keep monitoring and alerts functional after WebView destruction. Opening a page, displaying a capability, or aging a sample must never trigger hardware I/O.
- Require verified protocol evidence for hardware writes. Never change device settings during discovery, refresh, or monitoring.
- Route all device commands through the owning session's shared queue. Preserve verified observations even when an edit fails.
- Preserve device identity conservatively. Never merge peripherals by model, receiver serial, or slot alone.
- Keep model-specific behavior local. Promote it to the shared core only when another consumer needs the same semantics. Manufacturer is metadata.
- For hardware changes, report replay, simulation, and physical-device results separately. Identify untested connection modes.
