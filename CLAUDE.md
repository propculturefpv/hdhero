# HD Hero

Unofficial open firmware for the HDZero Goggles 2 (G2), based on Ripples 1.2.3.
Read `PLAN.md` for status and `DECISIONS.md` for choices already made.

## Commands

Everything runs in containers through one script.

| Command | Does |
|---|---|
| `.devcontainer/build.sh check` | firmware, emulator and tests side by side, then every menu page, the recorder, the live stream, the web page and the player. Run after each change. |
| `.devcontainer/build.sh firmware-g2` | ARM firmware, `build_goggle2/out/HDZERO_GOGGLE2-*.bin` |
| `.devcontainer/build.sh linux-g2` | G2 emulator, `build_emu_linux_g2/HDZGOGGLE` |
| `.devcontainer/build.sh test` | host tests (`test/run.sh`) |
| `.devcontainer/build.sh pages` | opens each page, screenshots in `emu-out/pages/`. Look at `contact.png`. |
| `.devcontainer/build.sh scenes` | screenshots of the in-flight warnings |
| `.devcontainer/build.sh recorder` | runs the built recorder on emulated ARM against fake media libraries (`test/recorder`) |
| `.devcontainer/build.sh live` | runs the built live stream server on emulated ARM and watches its stream (`test/live`) |
| `.devcontainer/build.sh web` | runs the built web page on emulated ARM and uses it like a browser (`test/web`) |
| `.devcontainer/build.sh player` | runs the clip player on emulated ARM against fake media libraries (`test/player`) |
| `.devcontainer/build.sh package` | inspects the built package: size, execute bits, libraries |
| `.devcontainer/build.sh dist` | collects package, SD card test bundle and emulator in `dist/`, or in the folder that `DIST_DIR` names |
| `.devcontainer/build.sh firmware-boxpro`, `dist-boxpro` | the app for the Box Pro, and its SD card test bundle |

Logs are in `tmp/logs/`. `test/run.sh` needs Linux: use `build.sh test` on macOS.

## Layout

- `src/core/product.h`: product name, version and web page. Change them only there.
- `rust/app`: the LVGL app, `HDZGOGGLE`. A library that CMake links with the C code that is not ours.
- `src`: C headers for what `rust/app` offers, used by the tests in C. Fonts, and Bosch's driver in `src/bmi270`.
- `rust/app/src/ui`: the menu, one file for each page. `test/ui` compares all it draws and does with a recording.
- `rust/app/src/ffi.rs`: generated from our own C headers. After changing a header, run `rust/app/bindings.sh`.
- `utilities/splash`: the logo of the startup screen. After a change, run `render.sh`.
- `rust/recorder`: the separate DVR process, `record`. `rust/app/src/dvr.rs` drives it.
- `rust/common`: log, trace, ini files, message queues and the shared memory between recorder and live stream. Same formats as `lib/log` and `lib/minIni`.
- `rust/web`: the page with the recordings, at <http://hdzero.local>. On the goggles it is `rtspLive web`, a second program in the same file, to save space. `src/page` has what the browser gets. To try it on a desktop: `cargo run -p web -- --folder CLIPS --state /tmp/x --port 8123 --interface en0`.
- `rust/aw-sys`: generated bindings to the closed media libraries and FFmpeg. Regenerate with `bindings.sh`, never by hand.
- `rust/live`: live stream server, `rtspLive`. The Wi-Fi scripts that `rust/app/src/ui/wifi.rs` writes start it.
- `rust/app/src/emulator`, `src/platform`: desktop build only
- `mkapp/app`: files copied into the app partition. `script/rc.sh` starts everything.
- `mkapp/hal`: RX and VA firmware, closed binaries
- `test`: host tests. `test/update` runs the flash scripts against fake chips. `test/drivers` compares all chip accesses with recorded ones; never re-record them to get a pass.

This repo builds only the app partition: a jffs2 image of at most 8,388,608
bytes. The bootloader, kernel and root filesystem are not in the source.

## Rules

- Never flash, connect to a device, or write to a block device.
- Never push, publish, or open a PR or issue without being asked.
- Closed binaries are carried byte for byte: `mkapp/hal`, `mkapp/app/ko`,
  `lib/softwinner`, `mkapp/app/app/record/libs`.
- Do not change G2 video timing, clock phase, OLED, power or RF register values
  unless porting a specific public commit. Cite it.
- Label claims `host-tested`, `emulator-tested` or `needs-hardware`. HD Hero is a
  very early beta and is being run on real goggles, but a feature counts as tried on them only
  when `DECISIONS.md` says so.
- A bug fix starts with a test that fails. If the host cannot test it, say why
  in the commit.
- Never skip or loosen a test. Never remove `-Werror`.
- Never merge upstream: there is no common ancestor. Port changes by hand and
  name the original commit and author.
- One logical change per commit. Keep `LICENSE` and credit people in `NOTICE.md`.
- Keep the names inside the firmware package. Stock goggles look for them.

## Things that bite

- The goggles have musl 1.1.18 with a 32-bit `time_t`. Do not turn on the `libc`
  crate's newer musl settings.
- LVGL calls need `lvgl_mutex`. The main loop holds it while pages run, so a
  page callback must not block.
- An update erases the partition the app and its scripts run from. Update code
  must not read `/mnt/app` after it starts.
- RX, VA and app are a matched set. An SD card test replaces only the app.
