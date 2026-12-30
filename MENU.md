# The new menu

Branch `menu-redesign`, from `a35189b`. It has run on Goggles 2 from
the SD card. **Nobody has flashed it yet.**
No page is still old.

## What works

| | Tested |
|---|---|
| All 21 pages in one design, on Goggles 2, BoxPro and Goggles 1 | `host-tested`; Goggles 2 also `emulator-tested`; `needs-hardware` |
| Every key does what it did before: 34,560 keys per goggle, 0 stories differ, apart from the changes in `DECISIONS.md` | `host-tested` |
| Each page left in every way, twice: list visible, same page selected, `leave` ran once | `host-tested` |
| One amber thing, no small or cut off text, no missing letters, in all 6 languages | `host-tested` |
| Channel detection of Spectrum | `host-tested`, thresholds `needs-hardware` |
| Firmware updates: same checks and scripts as before, new screens | `host-tested`, `needs-hardware` |

A clean clone builds, passes `build.sh check` and makes the same package, byte for byte.

**Size:** 8,070,856 of 8,388,608 bytes, so 317,752 are left. It was 7,957,380.
The larger letters cost more than the removed pictures gave back.

## Different from the mockups

- **Left out, as the firmware does not know it or it is slow:** recording time left, length of clips.
- **Existing words kept, as they are translated:** "Signal detected", "Dual", "Record Mode".
- **Scan Now** shows the percent too, and up to 8 results at once.
- **Notes left out:** CBR and VBR on Record Option (no room), the small preview of "VTX SENT" on ELRS, and "Toggle source" on Input (it was wrong on the G2).
- **The startup logo stays amber.** It is not part of the menu.
- **New texts are English only.**

## Setting the thresholds of Spectrum

They are guesses, in `rust/app/src/spectrum/detect.rs`: a signal starts 120 mV
above the noise and ends below 80 mV.

1. Storage: Logging on. Spectrum: Range 5.8G, Step 2, Peak Hold off.
2. All VTX off for one minute. This gives the noise.
3. One analog VTX on R3 at 25 mW, for 30 seconds each at 2, 10 and 30 m. Then the same with an HDZero VTX.
4. Both on, on R3 and R4, at 10 m.
5. Look in `HDZGOGGLE.log` on the card for `spectrum:` and `spectrum, mV:`, about one pair a second. The first has the noise (`floor`). The second has the strongest level within 10 MHz of each channel. Subtract the floor from it.

Level minus floor is what counts. Set `ENTER_MV` well above the highest one from
step 2, and below that of the VTX at 30 m. Set `LEAVE_MV` to about two thirds of
it. If one VTX makes other channels "In use" in step 3, raise `VALLEY_MV`.

## First on the goggles

Start with the SD card: `dist-menu/sd-test/README.txt`. It flashes nothing. Do
not start an update from the card.

1. Firmware, row "Installed": "HD Hero", RX 77, VA 198.
2. Is all text sharp, and nothing cut off at the edges of the display?
3. Open and leave some pages with Back, with the right button and by holding the dial.
4. Back to video and into the menu again. Change the channel from the radio while a page is open.
5. Source: HDZero and analog. Scan Now with a VTX on.
6. Spectrum: open, wait, leave. The video must come back.
7. Playback: previews, play, leave.
8. Record a clip.

Only then flash the package from `dist-menu/`.
