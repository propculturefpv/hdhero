# Official firmware audit

Compares this tree (Ripples 1.2.3, `66dc8f9`) with official `b084683`, and with
the old G2-only repository `hdzero-goggle2`. The trees share no git history, so
this was done by reading. Nothing had to be ported: every official change that
affects the G2 is already here, or solved another way.

All conclusions come from the source. None were tried on goggles.

## Checked first

**`28595a2`, external analog PAL.** Official wrote the PAL bit from a stored
value that was out of date after a live switch, then fixed which value it reads.
This tree removed that second write and keeps the stored value up to date.

**`e402e20` and `9448550`, bay power.** Official polls every 10 ms and decides
from the selected source. This tree switches at the moment analog video starts
or stops, and shuts the built-in receiver down first because both share one
input. Two real differences for a pilot:

- With power on Auto, official leaves the module powered in the menu if it is
  the selected source. This tree turns it off in the menu.
- Official also turns the module off when the display sleeps. This tree keeps
  it on, so returning video can wake the display.

**`36d0a26`, lowband over the backpack.** Official's one-line fix maps L1 to L8
to channels 1 to 8 but does not change the band. This tree finds the frequency
in a table that has the band as well, and switches both.

**`6d2a6ed` and `f8537b6`, timing and DVR scrolling.** All the register and
clock changes in `6d2a6ed` are present. `f8537b6` is only an FPGA file, and
both trees now carry the newer VA 198.

## Old G2 repository

| Commit | What it did | Here |
|---|---|---|
| `7a35124` | FPGA memory calibration: new VA, fixed 0x8e, clock drive 0x2aaa | Superseded. VA 198 is later. Drive strength is now 0x3fff and the phase table was retuned in `6d2a6ed`. |
| `513ac04` | Menu timing: 0x8e per source, clock drive 0x1555 in video | Superseded. Official ported it as `2f98115`, then removed it in `6d2a6ed`. |
| `1882e4a`, `f1ee45a` | Clock edge for the overlay, new VA | Superseded by the values in `6d2a6ed`. |
| `3d007fe`, `24d6aec` | HDMI input clock | Superseded by the direct 0x50 writes in `6d2a6ed`. |
| `1cb880b` | Locked 1080p24 | Present as `b0cad8c`. |
| `adb9f2d` | Slower signal strength polling | Present as `2e96166`. |

The old values were tuned for VA 176 and earlier. Do not mix them with VA 198.

## Update scripts

`65cfc77`, `37453f4` and `ee4b242` wrap each updater in braces, so the shell has
read all of it before the partition it lives on is erased. The rewritten scripts
do the same.

## Every official change since June 2025

Merge commits are left out. "Added lines are in the tree" was counted by script.

| Commit | Date | Author | Change | Status | Reason |
|---|---|---|---|---|---|
| `28595a2` | 2026-11-23 | Ligen | fix external analog pal display | superseded | `AV_Mode_Switch_fpga()` already writes register 0x80 from the standard just detected, and `av_pal[]` is kept in step. Same result. |
| `e402e20` | 2026-10-19 | Ligen | do not turn off external analog power at menu | superseded | Bay power follows live analog video through `goggle2_set_analog_video_active()`, and "On" stays on in the menu. |
| `93a816f` | 2026-10-17 | pitts-mo | Update it66021.c -restore HDMI input function | present | 2 of 2 added lines are in the tree. |
| `e2a78b6` | 2026-10-17 | Ligen | fix goggle v1 external analog power control | superseded | As above. The rest is for Goggle V1. |
| `9448550` | 2026-10-15 | ligen | fix external analog module power control | superseded | As above. Command polarity is the same: the G2 bay gets 1 for on. Official renamed the setting; see settings migration. |
| `7f5feac` | 2026-10-15 | Ligen | Update .gitattributes | rejected | Repository housekeeping. |
| `363162e` | 2026-08-24 | Ligen | Update VERSION to v9.6.0-rc1 | rejected | Official version number. |
| `db1b974` | 2026-08-19 | iforce2d | fixed HT cross-axis coupling on BoxPro (tilt was affecting pan and rol | superseded | BoxPro only. This tree has its own measured BoxPro angles. |
| `36d0a26` | 2026-08-08 | Ligen | elrs backpack support lowband channel switch | superseded | Backpack requests look up the shared frequency table, which holds HDZero L1 to L8 and switches the band too. The official map is only a fallback here. |
| `6d2a6ed` | 2026-07-30 | Ligen | [goggle2] update video timing | present | 17 of 17 added lines are in the tree. |
| `f8537b6` | 2026-07-29 | Ligen | fix dvr scrolling | superseded | FPGA file only, VA 184. Both trees now carry VA 198. |
| `c6d043d` | 2026-07-15 | Glenn Pringle | feat(clock): keep the clock page live even when only highlighted in th | present | 18 of 18 added lines are in the tree. |
| `ab26b96` | 2026-07-15 | Glenn Pringle | fix(clock): stop the live-clock refresh disturbing roller navigation | present | 25 of 25 added lines are in the tree. |
| `d853a16` | 2026-07-13 | Glenn Pringle | feat(clock): keep set-clock rollers tracking the live clock | present | 10 of 13 added lines are in the tree. |
| `15ae67b` | 2026-07-13 | Glenn Pringle | fix(clock): load current RTC time into set-clock rollers on page entry | present | 4 of 4 added lines are in the tree. |
| `cb0455e` | 2026-05-30 | Ligen | Update version | rejected | Official version number. |
| `fe4a805` | 2026-04-30 | Ligen | fix cmakelists | present | 1 of 1 added lines are in the tree. |
| `d2dea35` | 2026-04-30 | Ligen | update fpga ver | present | 45 of 56 added lines are in the tree. |
| `a96bd69` | 2026-04-30 | Ligen | slower dm6302 config speed | present | Only removes lines or changes modes; checked in the tree. |
| `82ea8f9` | 2026-04-26 | Saqoosha | Fix MSP_GET_BP_STATUS truncating last UID byte in ELRS bind display | present | 1 of 1 added lines are in the tree. |
| `82ae1ae` | 2026-03-18 | RaceMiata | Simulate scrollwheel with left/right buttons | present | 72 of 78 added lines are in the tree. |
| `7de78a3` | 2026-03-12 | RaceMiata | Fine-tune orbits and image | present | 12 of 12 added lines are in the tree. |
| `4157f61` | 2026-03-11 | fumimatsu | Guard language translation table bounds | present | 6 of 6 added lines are in the tree. |
| `fcf2c5e` | 2026-03-10 | RaceMiata | Pre-set orbit params in TP2825_init | present | 5 of 5 added lines are in the tree. |
| `2dd5d57` | 2026-03-10 | RaceMiata | Implement analog frame orbit | present | 39 of 45 added lines are in the tree. |
| `c70e5e5` | 2026-02-28 | RaceMiata | Fix brightened image on weak signal | superseded | BoxPro only. Analog tuning was reworked in this tree. |
| `2d8ed5a` | 2026-02-26 | Avinash H. Duduskar | Fix out-of-bounds access in IT66021_Get_VTMG() bubble sort | present | 1 of 1 added lines are in the tree. |
| `f1b6c45` | 2026-02-26 | Avinash H. Duduskar | drivers/video: Improve IT66021 EDID definitions and add new DTDs | present | 43 of 48 added lines are in the tree. |
| `e485d07` | 2026-02-20 | RaceMiata | Force AGC params | superseded | BoxPro only. Analog tuning was reworked in this tree. |
| `5d43f60` | 2026-02-11 | RaceMiata | Remove redundant I2C_Write call | present | Only removes lines or changes modes; checked in the tree. |
| `3926307` | 2026-02-11 | RaceMiata | Move merged goggle2 code in ifdef | present | Only removes lines or changes modes; checked in the tree. |
| `d360003` | 2026-02-09 | Ja | Fix boxpro if defined typo | present | 1 of 1 added lines are in the tree. |
| `0d1478b` | 2026-02-06 | pitts-mo | Update dm5680.c | present | 2 of 2 added lines are in the tree. |
| `4c639ca` | 2026-02-02 | RaceMiata | Fine-tune TP2825 output | superseded | BoxPro only. Analog tuning was reworked in this tree. |
| `c9c4598` | 2026-02-01 | RaceMiata | Fine-tune brightness/contrast. Undo 7/14 limit | superseded | BoxPro only. Analog tuning was reworked in this tree. |
| `66462f0` | 2026-02-01 | RaceMiata | Fix analog ghosting | superseded | BoxPro only. Analog tuning was reworked in this tree. |
| `9eae0ee` | 2026-01-31 | RaceMiata | sdcard icon includes !sdcard_ready state | present | 1 of 1 added lines are in the tree. |
| `a9ccacf` | 2026-01-30 | RaceMiata | correct record_pending state on REC_STOP | present | 1 of 1 added lines are in the tree. |
| `dd4ac0f` | 2026-01-30 | RaceMiata | stop retry if open record file failed | superseded | The recorder now answers each command. A failed start is an answer, not a guess. |
| `f14c3fc` | 2026-01-30 | RaceMiata | New flags record_pending, g_sdcard_ready | superseded | Both flags exist. The recording logic behind them was rewritten. |
| `4b62ba8` | 2026-01-28 | Ligen | force sync before record conf | superseded | The recorder settings now live in memory and are swapped in whole, so there is nothing to sync. |
| `2b6761b` | 2026-01-28 | RaceMiata | Fix ELRS baclpack DVR timed start/stop logic | present | 9 of 10 added lines are in the tree. |
| `3668cec` | 2026-01-27 | Ja | Fix rtc6715 L2 and L3 frequencies | present | 1 of 1 added lines are in the tree. |
| `2cc192a` | 2026-01-18 | RaceMiata | Filter out direction change events | present | 5 of 5 added lines are in the tree. |
| `7c02a56` | 2026-01-18 | RaceMiata | Filter out erratic scrollwheel events | present | 38 of 38 added lines are in the tree. |
| `90a7adb` | 2026-01-18 | RaceMiata | Add executable permission | present | Only removes lines or changes modes; checked in the tree. |
| `c0bc5c9` | 2026-01-12 | Paul Kendall | Check correct channel avoiding multiple changes | present | 1 of 1 added lines are in the tree. |
| `ff4cc49` | 2025-11-25 | ligenxxxx | fix goggle2 page_source analog module | present | 4 of 4 added lines are in the tree. |
| `a99ac07` | 2025-11-25 | Ligen | fix rc.sh | present | 8 of 8 added lines are in the tree. |
| `adf5563` | 2025-11-25 | Ligen | fix goggle2 1080p24 display | present | 2 of 2 added lines are in the tree. |
| `7b7e4c4` | 2025-11-25 | Ligen | fix goggle2 hdmi in record dot | present | 2 of 2 added lines are in the tree. |
| `502b727` | 2025-11-03 | Master92 | Fix some German translations | superseded | Later German translation is present. |
| `bf2c743` | 2025-11-04 | Master92 | Revert "Fixed garbled characters in Russian" | present | 54 of 56 added lines are in the tree. |
| `cd64f93` | 2025-11-03 | Master92 | Update font files | present | Merged, then changed further in one or both trees (9817 of 18579 added lines unchanged). |
| `bc45934` | 2025-11-03 | Master92 | Add missing German umlauts to font generation | present | Only removes lines or changes modes; checked in the tree. |
| `9b930b3` | 2025-11-03 | Master92 | Split Spanish characters and annotate | present | 1 of 1 added lines are in the tree. |
| `4eae324` | 2025-10-26 | fumimatsu | Update Japanese translations and add new keys | present | 23 of 25 added lines are in the tree. |
| `8283e97` | 2025-10-23 | ligenxxxx | Fixed garbled characters in Russian | superseded | Reverted by official in `bf2c743`. |
| `9432c2f` | 2025-10-22 | ligenxxxx | update translation | present | 42 of 42 added lines are in the tree. |
| `1f3610a` | 2025-10-22 | ligenxxxx | update chinese language translation | present | Merged, then changed further in one or both trees (5940 of 15417 added lines unchanged). |
| `8c9f01b` | 2025-10-22 | ligenxxxx | modify fan control page name | present | 1 of 1 added lines are in the tree. |
| `aa84dac` | 2025-10-22 | Ligen | undo | present | 2 of 2 added lines are in the tree. |
| `2f98115` | 2025-10-22 | Ligen | goggle2 fix menu mode video timing | superseded | Undone by `6d2a6ed`, which is present. |
| `75ead1d` | 2025-10-21 | ligenxxxx | goggle2 fix ddr calib | superseded | FPGA file only. Both trees now carry VA 198. |
| `5e6f64a` | 2025-10-21 | ligenxxxx | update goggle2 5680 fw | present | Receiver firmware file, identical in both trees. |
| `7d29de7` | 2025-10-21 | ligenxxxx | IT66021_Set_Pclk() support Phase fine-tuning | present | Merged, then changed further in one or both trees (7 of 10 added lines unchanged). |
| `f5a3ee0` | 2025-10-09 | ligenxxxx | dark dropdown | present | 53 of 54 added lines are in the tree. |
| `06eb1a9` | 2025-10-09 | ligenxxxx | fix keyboard size&position | present | 41 of 41 added lines are in the tree. |
| `f33db45` | 2025-10-09 | ligenxxxx | boxpro dark menu | present | 66 of 76 added lines are in the tree. |
| `b0277a2` | 2025-10-09 | ligenxxxx | fix merge conflict | present | 27 of 33 added lines are in the tree. |
| `b2d7be0` | 2025-09-21 | David Fischer | Add German Language | present | 294 of 305 added lines are in the tree. |
| `257224c` | 2025-09-04 | ligenxxxx | fix typo | present | 1 of 1 added lines are in the tree. |
| `b74acd3` | 2025-09-04 | ligenxxxx | fix typo | present | 1 of 1 added lines are in the tree. |
| `2e96166` | 2025-09-04 | ligenxxxx | create thread to get rtc6715 rssi per 100ms | present | 16 of 20 added lines are in the tree. |
| `ba783a1` | 2025-08-23 | pitts-mo | Update page_source.c -restore AnalogRX power state checking | present | 1 of 1 added lines are in the tree. |
| `a7ee8d2` | 2025-08-23 | pitts-mo | Update dm5680.c -platform specific DM5680_ExternalAnalog_Power logic | superseded | Official replaced it in `9448550`. |
| `75986be` | 2025-08-23 | pitts-mo | Update hardware-goggle2.c -remove AnalogRX power state change beep | present | Only removes lines or changes modes; checked in the tree. |
| `e2791fd` | 2025-08-23 | pitts-mo | Update hardware-goggle.c -remove AnalogRX power state change beep | present | Only removes lines or changes modes; checked in the tree. |
| `4c9958f` | 2025-08-23 | pitts-mo | Update main.c | present | Only removes lines or changes modes; checked in the tree. |
| `65cfc77` | 2025-08-14 | pitts-mo | Update update_boxpro.sh -graceful self update | superseded | The rewritten scripts are also read whole before they run. |
| `37453f4` | 2025-08-14 | pitts-mo | Update update_goggle2.sh -graceful self update | superseded | The rewritten scripts are also read whole before they run. |
| `ee4b242` | 2025-08-14 | pitts-mo | Update update_goggle.sh -graceful self update | superseded | The rewritten scripts are also read whole before they run. |
| `b6a44df` | 2025-08-12 | pitts-mo | Update update_goggle2.sh -duplicate merged to distinct goggle2 | superseded | Update scripts rewritten with checks. |
| `277ef4e` | 2025-08-12 | pitts-mo | Update update_boxpro.sh -duplicate merged to distinct boxpro | superseded | Update scripts rewritten with checks. |
| `30615f1` | 2025-08-08 | Ligen | modify page_analog_rssi note | present | 3 of 3 added lines are in the tree. |
| `b0cad8c` | 2025-08-01 | ligenxxxx | latency lock 1080p24 | present | Merged, then changed further in one or both trees (28 of 45 added lines unchanged). |
| `f84bb6e` | 2025-07-31 | pitts-mo | Update write_flashes.sh | superseded | Update scripts rewritten with checks. |
| `58e0923` | 2025-07-31 | pitts-mo | Update update_goggle.sh | superseded | Update scripts rewritten with checks. |
| `7abe3ab` | 2025-07-28 | pitts-mo | Update update_goggle.sh -add goggle2 | superseded | Update scripts rewritten with checks. |
| `bb9de76` | 2025-07-28 | pitts-mo | Update write_flashes.sh -add goggle2 | superseded | Update scripts rewritten with checks. |
| `f6aa53f` | 2025-07-25 | ligenxxxx | support hdzero 1080p24 | present | 25 of 32 added lines are in the tree. |
| `f37fc5d` | 2025-07-18 | ligenxxxx | create workflow to build and release goggle2 | present | 23 of 24 added lines are in the tree. |
| `b96e683` | 2025-07-18 | ligenxxxx | longer current version label size | present | 1 of 1 added lines are in the tree. |
| `1763956` | 2025-07-18 | ligenxxxx | fix typo | present | Merged, then changed further in one or both trees (5 of 7 added lines unchanged). |
| `9ce2a23` | 2025-07-18 | ligenxxxx | clear settings.json | present | 1 of 1 added lines are in the tree. |
| `5db1655` | 2025-07-18 | ligenxxxx | merge goggle2 | present | 14808 of 15251 added lines are in the tree. |
| `6a9e920` | 2025-07-11 | ligenxxxx | fix TP2825_Switch_Mode() define | present | 2 of 2 added lines are in the tree. |
| `2df87e3` | 2025-07-11 | ligenxxxx | [boxpro] fix top tem[erature update | present | 3 of 4 added lines are in the tree. |
| `e545e60` | 2025-07-11 | ligenxxxx | fix av in display | present | 85 of 93 added lines are in the tree. |
| `2ee4309` | 2025-07-11 | ligenxxxx | [boxpro]fix audio source select | superseded | BoxPro audio. Rewritten later in both trees. |
| `480bc61` | 2025-07-08 | cruwaller | Fix ELRS MSP channel and frequency handlings | present | 67 of 77 added lines are in the tree. |
| `9f2d8ea` | 2025-07-08 | ligenxxxx | [boxpro]fix analog video detect | superseded | BoxPro only, rewritten later in both trees. |
| `07cb6ff` | 2025-07-08 | ligenxxxx | fix page_record audio select | superseded | Audio moved to its own page. |
| `99c6f47` | 2025-07-02 | ligenxxxx | [boxpro]fix ht roll update | superseded | BoxPro head tracking, rewritten later. |
| `0284c20` | 2025-06-30 | ligenxxxx | fix analog_rssi calib bug | superseded | Rewritten later in both trees. |
| `2bdacb0` | 2025-06-30 | Ligen | Correct grammatical errors | present | 2 of 2 added lines are in the tree. |
| `f167db0` | 2025-06-30 | Ligen | calibrate analog rssi by R1 | superseded | Wording changed again later in official. |
| `a9ca5e7` | 2025-06-28 | fumimatsu | add JAPANESE language | present | 647143 of 678060 added lines are in the tree. |
| `826236e` | 2025-06-28 | ligenxxxx | calibrate analog rssi range | present | 141 of 163 added lines are in the tree. |
| `18026ea` | 2025-06-27 | Ligen | check hdzeor channel range on page source | present | 3 of 3 added lines are in the tree. |
| `29eb9fe` | 2025-06-27 | Ligen | check channel range | superseded | Channel limits are checked when settings load. |
| `01610d4` | 2025-06-22 | pitts-mo | Update setup.sh -reposition automated/manual build logic | present | 11 of 11 added lines are in the tree. |
| `68a87e7` | 2025-06-22 | pitts-mo | Update build_and_release_goggle.yml | present | 1 of 1 added lines are in the tree. |
| `34e239f` | 2025-06-22 | pitts-mo | Update build_and_release_boxpro.yml | present | 1 of 1 added lines are in the tree. |
| `0dd58ba` | 2025-06-22 | pitts-mo | Update setup.sh -fix condition from or to and | present | 1 of 1 added lines are in the tree. |
| `7f9f00f` | 2025-06-22 | pitts-mo | Update setup.sh -support automated build | present | 5 of 6 added lines are in the tree. |
| `d2d0f73` | 2025-06-22 | pitts-mo | Update setup.sh -add toolchain awareness | present | 14 of 16 added lines are in the tree. |
| `5cf85c9` | 2025-06-21 | pitts-mo | Rebuild fonts -add Chinese character /fix spanish script path | present | Merged, then changed further in one or both trees (11285 of 32510 added lines unchanged). |
| `49aebc7` | 2025-06-21 | Ligen | fix analog L1~L3 freq | superseded | Corrected again by `3668cec`, which is present. |
| `bc01e78` | 2025-06-20 | Ligen | update Chinese font | present | Merged, then changed further in one or both trees (6087 of 23577 added lines unchanged). |
| `a3f9b00` | 2025-06-20 | Ligen | fix rbtn_click() lvgl mutex | present | 2 of 2 added lines are in the tree. |
| `d744b53` | 2025-06-16 | ligenxxxx | [boxpro] fix playback ui | present | 55 of 57 added lines are in the tree. |
| `50402c7` | 2025-06-16 | ligenxxxx | optimize code | present | Merged, then changed further in one or both trees (5 of 7 added lines unchanged). |
| `e6332d9` | 2025-06-16 | ligenxxxx | boxpro support osd | present | 14 of 16 added lines are in the tree. |
| `5392389` | 2025-06-15 | ligenxxxx | google draw dot when record hdmi in | present | 20 of 26 added lines are in the tree. |
| `4f1b362` | 2025-06-15 | ligenxxxx | fix typo | present | 1 of 1 added lines are in the tree. |
| `f959b0c` | 2025-06-12 | pitts-mo | Update ru_ru.ini -refined wording | present | 2 of 2 added lines are in the tree. |
| `45b9df8` | 2025-06-11 | pitts-mo | Update zh_hans.ini -Chinese source page wording update | present | 3 of 3 added lines are in the tree. |
| `c62bc45` | 2025-06-11 | pitts-mo | Update ru_ru.ini -Russian source page wording update | superseded | Later Russian translation is present. |
| `23185e7` | 2025-06-11 | pitts-mo | Update es_es.ini -Spanish source page wording update | present | 3 of 3 added lines are in the tree. |
| `ef96d0e` | 2025-06-11 | pitts-mo | Update page_source.c -corrected source state wording | present | 1 of 1 added lines are in the tree. |
| `9c085a5` | 2025-06-11 | ligenxxxx | ignore build folder | superseded | Ignore file differs. |
| `d83dcaa` | 2025-06-09 | sumolx | Prevent chan from being displayed when not HDZ or Analog Module | present | 9 of 10 added lines are in the tree. |
| `771510e` | 2025-06-07 | sumolx | Fixed goggle bug where channel is being displayed when using analog | superseded | Replaced by `d83dcaa`, which is present. |
| `a5512e3` | 2025-06-05 | sumolx | Added note in regards to goggle expansion module. | present | 5 of 6 added lines are in the tree. |
| `b5e1172` | 2025-06-05 | sumolx | Fixed unresolved symbols for emulator (goggle and boxpro variants) | present | 16 of 20 added lines are in the tree. |
| `3255c6b` | 2025-06-05 | sumolx | Reduced preprocessors for boxpro and fixed analog RSSI | present | Merged, then changed further in one or both trees (38 of 74 added lines unchanged). |
| `7603a5f` | 2025-06-04 | sumolx | Fixed a fan issue thats been around forever! | present | 5 of 5 added lines are in the tree. |
| `31d4c23` | 2025-06-04 | sumolx | Fixed progress bar and fan control | present | 20 of 23 added lines are in the tree. |
| `13f262f` | 2025-06-04 | sumolx | Fixed Progress Bar size for updates | present | 5 of 5 added lines are in the tree. |
| `24b27bb` | 2025-06-03 | sumolx | Fixed Focus Chart Reference. | present | 6 of 8 added lines are in the tree. |
| `6107bd4` | 2025-06-03 | sumolx | Added new emulator stubs | superseded | The emulator was rewritten. |
| `4728969` | 2025-06-03 | sumolx | Reduced the number of preprocessors in favor for readability | present | Merged, then changed further in one or both trees (134 of 240 added lines unchanged). |
| `04d2777` | 2025-06-03 | sumolx | Auto Fan Control restord for boxpro. | present | Merged, then changed further in one or both trees (60 of 89 added lines unchanged). |
| `ce467dd` | 2025-06-03 | sumolx | Added TARGET_TYPE to lessen preprocessor usage. | present | Merged, then changed further in one or both trees (12 of 24 added lines unchanged). |
| `a49fec5` | 2025-06-03 | sumolx | Updated Readme and nix scripts. | superseded | Build files and README differ. |
| `c15a8c5` | 2025-06-03 | sumolx | Various fixes UI fixes and standardized usage of SOURCE mode for tp282 | present | Merged, then changed further in one or both trees (65 of 105 added lines unchanged). |
| `af572b3` | 2025-06-03 | sumolx | Fixed reference to app version | present | 1 of 1 added lines are in the tree. |
| `4555671` | 2025-06-03 | sumolx | working mkapp is refreshed upon build time | present | 3 of 3 added lines are in the tree. |
| `e892fbc` | 2025-06-02 | sumolx | Make working copies of mkapp and outputs | present | 19 of 20 added lines are in the tree. |
| `09b4343` | 2025-06-02 | sumolx | Added unique names for each workflow | present | 3 of 3 added lines are in the tree. |
| `79774ae` | 2025-06-02 | sumolx | Added workflow for boxpro | present | Merged, then changed further in one or both trees (17 of 26 added lines unchanged). |
| `5663d4c` | 2025-06-02 | sumolx | Updated BoxLite UI.  All UI is now in-sync.  Hardware testing next! | present | 150 of 160 added lines are in the tree. |
| `4d1ed64` | 2025-06-02 | sumolx | Synced UI options with boxpro. | present | Merged, then changed further in one or both trees (35 of 80 added lines unchanged). |
