# Baseline

Ripples `main` at `66dc8f9` (1.2.3), built unmodified on 2026-12-26 in the
`hdzero-dev` container on an Apple silicon Mac.

| Check | Result |
|---|---|
| ARM G2 firmware | builds |
| G2 emulator | builds, all 20 menu pages open |
| `test/run.sh` | passes (11 suites and 2 scripts) |
| `app.fex` | 7,553,240 of 8,388,608 bytes, 835,368 free |

SHA-256 of the closed G2 firmware, carried unchanged:

| File | Version | SHA-256 |
|---|---|---|
| `mkapp/hal/goggle2/HDZGOGGLE_RX.bin` | 77 | `060037745e8f26748a1e79a682343345263f226f9e0c6ebebb08e311013ab422` |
| `mkapp/hal/goggle2/HDZGOGGLE_VA.bin` | 198 | `f856493b283c1914f249a2a2fa003b50e51483411e2dbea54d0904e194a4ffc1` |

The kernel modules, `lib/softwinner`, the recorder libraries and the boot
updater are identical to official `b084683`.
