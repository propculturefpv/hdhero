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
