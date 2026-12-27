# Notes for Goggles 2 owners

Condensed from Nicholas Young's own notes (fork commits `35ca616`, `ee7d896`).

## Versions

- RX, VA and app are a matched set. A normal update writes all three.
- `va` on the Firmware page is read from the FPGA itself. It is the best sign of
  whether an update really took.

| VA | Comes from |
|---|---|
| 176 | official `Rev20250715`, the public release |
| 184 | tip of the old `hdzero-goggle2` repository, never released |
| 191 | official repository, before the DVR scrolling fix |
| 198 | official repository from `d439d65` on, Ripples 1.2.3, and HD Hero |

- Do not compare app version numbers between firmware lines. Compare VA.

## Updating

- The package goes in the root of the card. Exactly one file whose name contains
  `HDZERO_GOGGLE2`.
- The updater does not refuse older versions.
- Losing power during an update is the real risk. Use a full battery.
- There is no copy of the old firmware on the goggles. Keep the package you are
  running now, above all if HDZero support sent it to you.

## Recovery

The update script run without an argument takes the package from the root of the
card. So a recovery card is an ordinary card with one package on it. Leave it as
it is until the goggles have started properly.

## Recording

- Prefer `.ts` to `.mp4`. A `.ts` file cut short by a power loss still plays up to
  that point. An `.mp4` file usually does not.
- The scrolling picture fault gives a valid file. Repair tools cannot fix it, and
  it is not a card fault.
- The clock can lose its time without power. Do not sort flights by file date.
