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
- [ ] State machine review and tests
- [ ] Restart after an unasked stop (#595), no loops
- [ ] Analog capture write-up and diagnostics (Ripples #4)

## Phase 4: pilot features
- [ ] Warning before the display sleeps (#602)
- [ ] Acknowledge low battery (#582)
- [ ] Telemetry subtitles (#600)
- [ ] Packaging test (#628)
- [ ] Per-device Wi-Fi password, SSH off by default
- [ ] Settings migration and damaged settings

## Phase 5: identity
- [ ] One header for name, version, URL
- [ ] Version page, startup notice, README, theme, artwork
- [ ] `NOTICE.md`

## Finish
- [ ] Spectrum analyzer from Nicholas's fork
- [ ] Skeptical review of the full diff
- [ ] Clean clone build, `dist/`, `MORNING.md`
