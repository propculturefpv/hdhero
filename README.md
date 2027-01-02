# HD Hero

Open firmware for the HDZero Goggles 2 and Box Pro, based on
[Ripples 1.2.3](https://github.com/LVTY-AI/hdzero-goggle) and the
[official HDZero source](https://github.com/hd-zero/hdzero-goggle).

**Unofficial. Not made, endorsed or supported by HDZero, Divimath or Ripples.**

> **HD Hero is a very early beta. Expect rough edges.** It is being run on real
> goggles, from an SD card, so nothing gets flashed. Feedback is welcome in the
> [Prop Culture Discord](https://discord.gg/tNTTPzkrra).

**[Download and guide](https://hdhero.propculturefpv.com/guide/)** ·
**[Website](https://hdhero.propculturefpv.com)**

![The menu, Spectrum, Scan Now and Playback, from the emulator with simulated signals and clips](docs/overview.webp)

## What it adds to Ripples 1.2.3

- **A new menu.** One design on all 21 pages, with large text, and one color that
  only ever shows where the dial is.
- **Safer updates.** The whole package is checked before anything is erased.
  Every erase and write is checked and read back. A failure is shown as one.
- **Recording that recovers.** If recording stops by itself, it starts again and
  tells you.
- **Telemetry beside each clip**, as an `.srt` subtitle file.
- **Recordings in a browser.** Turn it on, on the Wi-Fi page, and open
  `http://hdzero.local` on the same network to watch, download, rename and delete clips.
  It is off until you do, as it has no password: anyone on that network can use it.
- **Low battery warning you can silence.** It comes back at the critical level.
- **A warning before the display sleeps.**
- **Its own Wi-Fi password** on each goggle, shown on the Wi-Fi page. SSH is off
  until you turn it on.
- **Spectrum page**: a sweep of the 5.8 GHz band with the analog receiver. See
  [docs/spectrum-analyzer.md](docs/spectrum-analyzer.md).

HD Hero is for the Goggles 2 and the Box Pro, each with its own download.

## Try it from the SD card

This changes nothing in the firmware on the goggles.

The [guide](https://hdhero.propculturefpv.com/guide/) goes through it step by step.
To use your own build, copy everything in `dist/sd-test/` (Goggles 2) or
`dist-boxpro/sd-test/` (Box Pro) to the root of a FAT32 card without any
`HDZERO_*.bin` on it. To go back, take the card out and restart.

## Flash it

The beta is the SD card version. The build also makes a package to flash, at your own
risk:

1. Have the package of your current firmware ready, so that you can go back.
2. Copy one `HDZERO_GOGGLE2-*.bin` to the root of the card. Only one.
3. Use a full battery. Open Firmware, then Update Goggle.
4. Do not switch off until the screen says the update has completed.

The package keeps the file names stock firmware looks for, so stock can install
it, and HD Hero can install stock. An update started from stock runs the stock
updater, without the new checks.

RX, VA (the video FPGA) and app are a matched set. The Firmware page should show
`rx0: 77 rx1: 77 va: 198`.

## Build

You need Docker. On Apple silicon it needs to run `linux/amd64` images.

```
.devcontainer/build.sh check        # firmware, emulator, tests, package, all pages
.devcontainer/build.sh firmware-g2  # build_goggle2/out/HDZERO_GOGGLE2-*.bin
.devcontainer/build.sh linux-g2     # build_emu_linux_g2/HDZGOGGLE
.devcontainer/build.sh test         # host tests
.devcontainer/build.sh dist         # collect the results in dist/
```

The first run downloads the ARM toolchain. The same commit always gives the same
package, byte for byte.

The emulator is described in [docs/emulator.md](docs/emulator.md).

This repository builds the app partition only. The bootloader, kernel and root
filesystem are not in the source. The RX and VA firmware, the kernel modules and
the video libraries are closed and carried unchanged.

## More

- [What changed in each version](CHANGELOG.md)
- [Choices made](DECISIONS.md), [plan](PLAN.md), [baseline](docs/baseline.md)
- [What was compared with the official source](docs/upstream-audit.md)
- [Analog recording on the G2](docs/analog-dvr.md)
- [Notes for G2 owners](docs/goggle2-notes.md)

## License

MIT, see [LICENSE](LICENSE). Some parts have other terms, and for some the terms
are unclear. Read [NOTICE.md](NOTICE.md) before you pass this on.
