# Notice

HD Hero is unofficial. It is not made, endorsed or supported by HDZero, Divimath
or Ripples. Product names belong to their owners and are used only to say which
hardware this is for.

## Credits

HD Hero is a small set of changes on other people's work, under the MIT license
in `LICENSE`, copyright (c) 2022 The HDZero Goggle Project.

- **HDZero / Divimath**, for the goggles and for publishing the firmware source.
- **Justin Ripley (Ripples)**, for Ripples 1.2.3, on which this is based.
- **Contributors to both**, with their full history kept in this repository. By
  number of commits: Ligen, bkleiner, Master92, Paulo Cabral, Paul Kendall,
  pitts-mo, sumolx, Nikolas Saf, RaceMiata, sat1l, Vasyl Demianov, sanderpuh,
  shannonbaker, Kolja Lampe, cruwaller, Brent Hall, Chris Chu, Corbin Smith,
  Glenn Pringle, fumimatsu, and many more. `git shortlog -sn` lists everyone.
- **Nicholas Young**, for the spectrum analyzer and the notes for G2 owners.

## Third-party source code

| Part | Where | License found in the files |
|---|---|---|
| LVGL 8.3.5 | `lib/lvgl` | MIT upstream; the license file is missing from this copy |
| minIni | `lib/minIni` | Apache 2.0 |
| esp-serial-flasher | `lib/esp-loader` | Apache 2.0 |
| pl_mpeg (emulator only) | `lib/pl_mpeg` | MIT |
| BMI270 driver, Bosch | `src/bmi270` | BSD 3-clause |
| Orientation filter, Sebastian Madgwick, 2011 | `rust/app/src/head_tracker/fusion.rs`, translated from his C code | **unclear**: that file named no license |
| Allwinner sample code | parts of `rust/app/src/player`, ported from C | **unclear**: "Copyright Allwinner Tech", no license |
| Recorder | `rust/recorder` | rewritten in Rust from the Allwinner and Divimath code that was in `src/record`, so the same open question applies |
| Media library bindings | `rust/aw-sys/src/bindings.rs` | generated from the headers in `lib/softwinner` and `lib/ffmpeg`; their terms apply |
| Rust standard library, `libc` crate | linked into `record` and `rtspLive` | MIT or Apache 2.0 |

## Binaries without source here

All are carried unchanged from Ripples, except `mkfs.fat`, which is restored from
this repository's own history.

| Part | Where | Terms |
|---|---|---|
| RX and VA firmware | `mkapp/hal` | **unclear**: closed, no license text |
| Allwinner media libraries | `lib/softwinner` | **unclear**: closed, no license text |
| Kernel modules | `mkapp/app/ko` | marked GPL or GPL v2; **no source here** |
| FFmpeg 5.0.1 | `lib/ffmpeg` | LGPL v3 or later, by its own build text; **no source or offer here** |
| BusyBox 1.27.2 | `mkapp/app/services/busybox` | GPL v2; **no source or offer here** |
| dosfstools 4.2 | `mkapp/app/services/dosfstools` | GPL v3 or later; **no source or offer here** |
| ALSA tools | `mkapp/app/app/record/audio` | GPL v2; **no source or offer here** |
| Dropbear 2022.83 | `mkapp/app/services/dropbear` | MIT style |
| curl 7.79.1 | `mkapp/app/services/tinycurl` | curl license |
| BearSSL | `mkapp/app/services/bearssl` | MIT |

The license names for BusyBox, dosfstools, ALSA, Dropbear, curl, BearSSL and
LVGL are those of the projects themselves. The files here do not state them.

## Fonts and artwork

| Part | Where | Terms |
|---|---|---|
| Montserrat (Medium, and Bold 7.222) | `utilities/font`, menu fonts, and parts of it in `rust/web/src/page` | SIL Open Font License |
| Noto Sans CJK | `utilities/font`, menu fonts | SIL Open Font License |
| Font Awesome 5 Free | `utilities/font`, menu fonts | SIL Open Font License |
| Roboto Mono | `src/fonts` | Apache 2.0 or SIL OFL, depending on the release |
| **Conthrax** | `src/fonts/conthrax_*.c`, OSD | **unclear**: commercial font by Typodermic; the free version has limits on embedding |
| **SimHei** | `utilities/font/simhei.ttf`, Chinese menu text | **unclear, likely not allowed**: "Microsoft supplied font", all rights reserved |
| **HYGothic** | `lib/lvgl/lvgl/src/font/korean.ttf` | **unclear, likely not allowed**: copyright HanYang Systems |
| **Arial** | `lib/lvgl/lvgl/src/extra/libs/freetype/arial.ttf` | **not free**: Monotype license; only a file in the source tree |
| Flight controller OSD fonts | `mkapp/app/resource/OSD/FC` | **unclear**: from Betaflight, INAV, ArduPilot and others |
| Icons and OSD pictures | `mkapp/app/resource/OSD/GOGGLE` | from HDZero and Ripples, under their MIT repositories |
| Chip data sheets (ITE) | `docs/*.pdf` | **unclear**: vendor documents |

## The download

The SD card test on the website has the app and the recorder. It has none of the
binaries in the table above. It does have Conthrax, drawn into the app as pixels, as
in the firmware from HDZero and Ripples.

## Where to find source

The binaries came with Ripples, without source. These are the releases that they
name themselves, from their own projects:
[BusyBox 1.27.2](https://busybox.net/downloads/busybox-1.27.2.tar.bz2),
[FFmpeg 5.0.1](https://ffmpeg.org/releases/ffmpeg-5.0.1.tar.xz),
[dosfstools 4.2](https://github.com/dosfstools/dosfstools/releases/download/v4.2/dosfstools-4.2.tar.gz).
How they were configured, and the source of the kernel modules, is not known here.

If something of yours is here and should not be, please open an issue.

## Still open

This list says what was found. It is not legal advice. The files are the same ones
that HDZero and Ripples publish. These questions are not settled:

1. A source offer, or the source, for the GPL and LGPL binaries.
2. Conthrax, SimHei, HYGothic and Arial: get a license, or replace them.
3. The closed Allwinner and Divimath files. Ripples and HDZero publish them, but
   no text here says that others may.
