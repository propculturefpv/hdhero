# Plan

Labels: `host-tested`, `emulator-tested`, `needs-hardware`.

## Phase 0: baseline
- [x] Clone, remotes, branch
- [x] Unmodified ARM firmware, emulator and tests pass
- [x] Sizes, hashes, screenshots (`docs/baseline.md`)
- [x] One check command, page walker

## Phase 1: never brick a goggle
- [x] Checked erase, write and read-back with retries, all updaters
- [x] Whole package validated before the first erase
- [x] Real failures reach the screen; success only after the script has ended
- [x] Fault injection tests with fake chips
- [x] Package names unchanged

## Phase 2: reconcile with official
- [x] `docs/upstream-audit.md`
- [x] First-look commits
- [x] g2-legacy timing comparison
- [x] Nicholas's fork reviewed: SD format fix already covered, spectrum analyzer to port

## Phase 3: DVR
- [x] State machine review and tests
- [x] Restart after an unasked stop (#595), no loops
- [x] Analog capture write-up and diagnostics (Ripples #4)

## Phase 4: pilot features
- [x] Warning before the display sleeps (#602)
- [x] Acknowledge low battery (#582)
- [x] Telemetry subtitles (#600)
- [x] Packaging test (#628)
- [x] Per-device Wi-Fi password, SSH off by default
- [x] Settings migration and damaged settings

## Phase 5: identity
- [x] One header for name, version, URL
- [x] Version page, startup notice, README, theme, artwork
- [x] `NOTICE.md`

## Finish
- [x] Spectrum analyzer from Nicholas's fork
- [x] Skeptical review of the full diff
- [x] Clean clone build, `dist/`, `MORNING.md`

## Known, not done
- [ ] New texts are English only
- [ ] `scan_freq_table` still labels analog L band 5333..5613 MHz (tuner is right)
- [ ] Online updates: need signed packages, separate design

## Port to Rust (branch `rust`)

Goal: all of our own code in Rust. One program at a time, so that it always
builds. The closed libraries, FFmpeg and LVGL stay C behind bindings.

- [x] Toolchain and checked bindings
- [x] Recorder, `record`. `host-tested`, `emulator-tested`, `needs-hardware`
- [x] Live stream server, `rtspLive`. `host-tested`, `emulator-tested`, `needs-hardware`
- [x] The app, `HDZGOGGLE`. It is a library, `rust/app`, that CMake links with
      the C code that is not ours.
  - [x] `src/util` and `src/platform/paths.c`. `host-tested`, `emulator-tested`, `needs-hardware`
  - [x] `src/driver`, for all three products.
        `host-tested`, `emulator-tested`, `needs-hardware`
  - [x] `src/core`: battery, head tracker, spectrum, sleep, self test,
        subtitles, ESP32 loader port, settings, OSD packets,
        ExpressLRS backpack,
        channel scan, switching sources, threads, dial and buttons, recording control,
        what is drawn over the video, start and main loop.
        All of `src/lang`. `host-tested`, `emulator-tested`, `needs-hardware`
  - [x] `src/player`: clips, and the sounds of the audio test
  - [x] `lib/log`, except for the few lines that take any number of arguments,
        which Rust cannot offer to C. `host-tested`, `emulator-tested`
  - [x] `src/emulator`: the receiver, keyboard and video of the emulator. `emulator-tested`
  - [x] `src/ui`: the menu with its 21 pages. `host-tested`, `emulator-tested`, `needs-hardware`
  - Stays C, because it is not ours: LVGL, FFmpeg, the closed libraries,
    `lib/esp-loader`, `lib/minIni`, and Bosch's driver in `src/bmi270`
- [x] Nix build: firmware for all three products, and the host tests. `host-tested`, `needs-hardware`

## Menu redesign (branch `menu-redesign`)

- [x] One design for all 21 pages. `host-tested`, `emulator-tested`, `needs-hardware`
- [x] Spectrum tells which channels are in use. `host-tested`, `emulator-tested`
- [ ] Measure its thresholds on goggles, see `MENU.md`
- [ ] Translate the new texts
