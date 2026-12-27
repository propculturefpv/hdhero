# Good morning

## 1. In short

- **It builds, and all tests pass.** Two clean clones gave the same package, byte
  for byte. All 21 menu pages open in the emulator. The app image is 7,570,000
  bytes or so, with about 818,000 to spare.
- **The one thing to know: nobody has run this on goggles.** Nothing below is
  proven on hardware. Start with the SD card. Do not flash first.

`dist/` has the package, `sd-test/`, the emulator for Linux and Mac, and
`SHA256SUMS`. On this Mac:
`BUILD_DIR=$PWD/dist/emulator/macos-arm64 ./run-native.sh`

## 2. What changed since Ripples 1.2.3

H = host-tested, E = emulator-tested. **All of it is also `needs-hardware`.**

| Change | Label | Commit |
|---|---|---|
| Updates: package checked before any erase; every erase and write read back; real failures shown | H | `070f9a8` `b851e9a` `27388bc` |
| Recording restarts by itself and says so (#595) | H | `308f99d` `f7dd4c9` `49b4342` |
| Low battery warning can be silenced, returns at critical (#582) | H E | `c446ab6` |
| Warning 15 s before the display sleeps (#602) | H E | `48ecd6d` |
| Telemetry as `.srt` beside each clip (#600) | H E | `dc06925` |
| Package test for execute bits and libraries (#628) | H | `ef96a9d` |
| Own Wi-Fi and root password per goggle, settings from stock and damaged files | H E | `874fa03` |
| Your spectrum analyzer, with fixes | H E | `668d3a3` `fcb97ac` |
| Name, notice, Firmware page, amber theme | E | `3d33ded` |
| Logging for squashed analog recordings (Ripples #4) | H | `c9b80b6` |

Bugs found on the way, older than this fork:

- `mkfs.fat` was damaged (`dc719cc`). The Wi-Fi channel setting did nothing (`49da3ba`).
- Analog L band showed the wrong MHz in scan results (`c4fbe0f`).
- A card still in use could be "repaired" and damaged (`14bf88e`).
- File names on the card could run commands as root (`1f0302b`).

From official and g2-legacy nothing needed porting: `docs/upstream-audit.md`.

## 3. Not done or not proven

- **Ripples #4 (green, squashed analog DVR) is not fixed.** The cause may be in the
  closed FPGA. `docs/analog-dvr.md` says what to log.
- If power or the app write fails in the middle of a flash, the goggles may need
  the recovery card. Better checks do not remove that risk.
- Updating **from stock** runs the stock updater, without the new checks.
- The spectrum sweep's timing and direct ADC read are untested on a receiver.
- New texts are English only. The nix build and the Goggles 1 and BoxPro builds
  were not run.
- **Not ready to publish.** `NOTICE.md` lists unclear terms: Conthrax, SimHei,
  HYGothic, Arial, the Allwinner files, and GPL programs without a source offer.

## 4. Hardware test plan, least risky first

Before you start: have the package you run now and official recovery files on a
second card. Note the versions on the Firmware page. Write down your settings.

1. **SD card on the bench.** Copy `dist/sd-test/` to a FAT32 card. No video source,
   and air moving over the goggles. Firmware page says HD Hero. Take the card out: old firmware is back.
   Read its `README.txt`; do not use any Update entry in this mode.
2. **Menus.** Every page, the dial, both buttons. Wi-Fi page shows a password.
3. **HDZero live video.** Channel change, 720p60 and 90, OSD in place.
4. **Analog,** built-in and bay. Then the Spectrum page with one VTX on.
5. **HDMI in.**
6. **DVR.** Record all three sources, `.ts` and `.mp4`. Check the `.srt`. Pull the
   card while recording: it warns, and records again when the card is back. Fill
   a card. Turn on Logging for an analog clip and keep the log.
7. **ELRS backpack.** Channel change from the radio, also while on Spectrum.
8. **Power and sleep.** Leave the goggles still: warning, then dark. Lower the
   supply voltage: warning, click, silent, back at critical.
9. **Flash, last.** Only with recovery files at hand and a full battery. First
   from your current firmware. Check `rx0: 77 rx1: 77 va: 198`. Then flash HD Hero
   from HD Hero once, to test the new updater. Repeat 3 to 6: only now are the new
   recorder and scripts in use.

## 5. Decisions you may want to reverse

All are in `DECISIONS.md`. The likeliest:

- Telemetry files are on by default (Record OSD = Both). (14)
- The default password is replaced while Wi-Fi is off, so a phone that knew
  `divimath` must be told the new one. (15)
- Recording retries after 1, 3 and 10 s, then rests a minute. (11)
- Name HD Hero, version 0.1.0-rc1, no web page: `src/core/product.h`. (17)
- Amber instead of red, text instead of the HDZero logo. (18, 19)
- Bay power on Auto turns the module off in the menu, as Ripples does. (10)
- Commits are unsigned, because 1Password needs you there. (9)
