# Spectrum Analyzer

Written by Nicholas Young. `emulator-tested` with simulated signals; the receiver
and the ADC mapping are `needs-hardware`.

A swept-tuner spectrum display for the 5.8GHz band, drawn from the goggles' own
analog receiver.

## What it is, and what it is not

This is a **band scanner**, not an FFT analyzer. It retunes the RTC6715 analog
receiver across a frequency range one step at a time and records its RSSI
detector voltage at each step. That means:

- Resolution is limited by the receiver's IF bandwidth, which is a few MHz. Two
  VTXs 2MHz apart will not resolve as two peaks.
- The vertical scale is relative, not dBm. The RSSI pin is an uncalibrated log
  detector, and antenna and LNA response vary across the band. Use it to
  compare signals, not to measure them.
- It covers 5325 to 5945MHz only. It cannot see 2.4GHz control links or
  1.3GHz video.

What it is good for: finding which channels are occupied before you arm,
spotting an interferer, seeing how far a VTX splatters into its neighbours, and
comparing antennas.

## Hardware support

| Model | Supported | Why |
|---|---|---|
| HDZero Goggle 2 | Yes | Internal RTC6715 analog receiver |
| HDZero Box Pro | Yes | Internal RTC6715 analog receiver |
| HDZero Goggle V1 | No | No internal analog receiver; the bay module does its own tuning |

On V1 the menu entry is not compiled in at all.

## Using it

Open the menu and select **Spectrum**. The sweep starts when the page opens and
stops when you leave it.

| Control | Effect |
|---|---|
| Range | `5.8G` = 5645-5945MHz (bands A/B/E/F/R), `Wide` = 5325-5945MHz (adds band L), `Zoom` = 80MHz around your selected channel |
| Step | 2, 4 or 8MHz per bin. 2MHz is the finest the synthesiser resolves; 8MHz sweeps roughly four times faster |
| Peak Hold | Keeps the highest level seen at each frequency, drawn in grey under the live amber trace |
| Reset Peaks | Clears the peak-hold trace |

The line under the chart reports the strongest bin, the nearest channel name to
it, the current range and step, and how long one sweep took.

**The analog picture will break up while this page is open.** On Goggle 2 the
tuner being swept is the same one that feeds the analog video path. That is
expected, and it stops as soon as you leave the page. The intended use is
checking the band while you are on HDZero digital, which receives on separate
hardware and is unaffected.

If the readout says `(slow ADC)`, the fast register path was unavailable and
the sweep fell back to the original sampling method. It still works, just about
ten times slower per sweep.

Try it from the SD card first; see the README.

## How it works

`rust/app/src/spectrum.rs` owns a thread that retunes the receiver and samples RSSI.
Two things make the sweep fast enough to watch:

- **Tuning by frequency.** The driver previously only knew a 48 entry channel
  table. The encoding behind that table is `f_lo / 2 = N * 32 + A` against a
  479MHz IF, with `A` in register bits [6:0] and `N` in [12:7], so
  `rtc6715_freq_to_reg()` reproduces every published entry exactly and reaches
  any 2MHz point in between. Only register `0x01` changes during a sweep, so
  `rtc6715_tune_fast()` skips the constant one.
- **Reading the ADC directly.** `gpdac0_get()` forks the `awr` helper, writes a
  file, sleeps 10ms and parses it back, which is fine ten times a second and
  hopeless for a sweep. `gpdac0_get_fast()` maps the GPADC data register through
  `/dev/mem` and reads it. If that fails for any reason it falls back to the
  original path.

The page owns the receiver only while it is open, and hands it back on your
selected channel when it closes.
