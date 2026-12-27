# Analog DVR: squashed picture with green fill

Ripples issue #4. On one Goggles 2, analog recordings are squashed and partly
green with VA 198, and clean with VA 184. HDZero recordings are fine.

**Status: not fixed.** The evidence points at the closed video FPGA (VA), not
the recorder. This page says why, and how to settle it. `needs-hardware`

## How the recorder picks size and format

| | Analog, NTSC | Analog, PAL | HDZero 720p60 |
|---|---|---|---|
| Capture size | 1280x720 | 1280x720 | 1280x720 |
| Capture rate setting | 50 | 50 | 60 |
| Pixel format | NV21 | NV21 | NV21 |
| Encoder | 1280x720 H.265, 60 fps | 1280x720 H.265, 50 fps | 1280x720 H.265, 60 fps |

- `app_switch_to_analog()` always asks for `VR_720P50`. `dvr_write_vi_conf()`
  turns that into 1280x720 at 50.
- `dvr_update_record_conf()` sets the encoder. PAL or NTSC changes only its rate.
- `vi2venc_createVipp()` passes the size to the capture driver with a fixed
  format. Nothing reads back what the FPGA really sends.

Official `b084683` sets the same sizes, rates and format.

## What that means

- The recorder expects 1280x720 whatever VA is installed. If VA 198 sends an
  analog frame of another shape, the driver would still fill a 1280x720 buffer.
  Lines that never arrive stay zero, and zero in NV21 shows as green.
- HDZero uses the same size, format and encoder on the same goggles and is
  clean. That makes the encoder an unlikely cause.
- The capture rate says 50 even for NTSC. That is odd, but it was also so with
  VA 184, where recordings are clean. It is not enough to explain this alone.
- Only one pair of goggles is reported, so a setting or a hardware difference
  is still possible.

## Settle it on goggles

**Without any logging.** Look at the `.jpg` beside a bad clip. It is made from a
raw frame of the same capture, by a different encoder.

- Squashed and green too: the fault is before the encoder. Suspect the FPGA.
- Clean: the fault is in the video encoder path. Then this page is wrong.

**With logging.** Turn on Storage > Logging. Record ten seconds each of analog
NTSC, analog PAL and HDZero, then read `dvr_dbg.log` on the SD card. Each start
writes two lines.

`capture source=... pal=... fpga[80]=... tp2825[01]=...` is how the app had set
the hardware. `pal` and `pal_set` should agree, and `fpga[80]` should be `00` for
NTSC and `10` for PAL.

`raw frame 1280x720 ... picture=L,T-R,B green=N% black=N%` is what arrived.

| Raw frame says | Meaning |
|---|---|
| Picture spans top 0 to bottom near 712, green 0% | Capture is good. Look at the encoder. |
| Bottom well short of 712, green above 0% | The FPGA sent fewer lines than 720. |
| Right well short of 1272, or odd black bars | The FPGA sent shorter lines. |
| `pal` and `pal_set` differ | The app set the wrong standard. That is ours to fix. |

If the numbers show a steady smaller size, the capture size can be set to match.
Until someone has those numbers, changing it would be a guess.
