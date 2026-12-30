# Every page of the menu

What each page had before the redesign, taken from the code at `a35189b`. A
line is ticked when the new design has it. What is not ticked was left out on purpose. Rows are in the order of the
dial. "Skipped" means visible, but the dial goes past it.

The order in the list is the order here. G2 has all 21 entries.

## All pages

- Holding the dial goes back to the list, except where a page says otherwise.
- The last row is Back, except where a page says otherwise.
- `leave` runs once, whichever way the pilot goes.

## 1. Scan Now

- [x] Modes: HDZero, Analog, Auto. Goggles 1 has only "Rescan".
- [x] Last scan, only if there are results.
- [x] Progress bar and "Scanning..." while a scan runs. It blocks input.
- [x] States: Scan Ready, Scanning Done, Scanning Done. No Signals Found, Last scan.
- [x] Results, strongest first: channel, HDZero (wide or narrow if the bandwidth is Auto) or analog, percent.
- [x] Dial stops at both ends, does not wrap. Press shows the video.
- [x] Hold: from the results to the modes, then to the list.
- [x] G2: note while the built-in receiver borrows the bay, and what choosing an analog result does to the expansion module.
- [x] Goggles 1 scans at once when opened without results.
- [x] The scan at the start opens this page by itself, and any button ends it.
- [x] The last mode is saved.

## 2. Source

- [x] Auto (not Goggles 1), with the channel and what it is for.
- [x] HDZero with its channel.
- [x] Analog: channel, or "Expansion Module" (G2), or signal state (Goggles 1).
- [x] HDMI In and AV In with signal or no signal.
- [x] HDZero BW: Wide, Narrow, Auto.
- [x] Analog Module: Built-in, Expansion (G2).
- [x] Analog Ratio: 4:3, 16:9.
- [x] Display Pattern: Normal, Color Bar, Grid, All Black, All White, Boot logo. Only with self-test. Leaving resets it.
- [x] Note "Analog input requires Expansion Module": wrong on the G2, goes away there. Gone.

## 3. Image Setting

- [x] Opens the panel over the live picture, except with HDMI In, where only the page is shown.
- [x] Shows Panel, Brightness, Saturation, Contrast, Panel Auto Off (1, 3, 5, 7 min, Never).
- [x] Panel over the picture: Source (HDZero, Analog), the five above, Back, Reset All, "Loading...".

## 4. OSD

- [x] OSD Orbit: Off, Min, Max.
- [x] OSD Mode: 4x3, 16x9. The position preview can change it too.
- [x] At Startup: Show, Hide, Last.
- [x] Adjust OSD Elements: opens the preview with Mode, Protocol, Element, Show, Pos-X, Pos-Y, Save, Cancel, Reset.
- [x] Note: all elements are shown in the preview, 1280x720 canvas, positions per mode, Show shared by both.

## 5. Power

- [x] Battery: number of cells found. Skipped.
- [x] Cell Mode: Auto, Manual.
- [x] Cell Count: slider. Skipped with Auto.
- [x] Warning Cell Voltage: 2.80 to 4.20.
- [x] Voltage Calibration: -2.50 to 2.50 V.
- [x] Display Mode: Total, Cell Avg.
- [x] Warning Type: Beep, Visual, Both, Gradual.
- [x] Gradual Start Voltage: skipped unless Gradual.
- [x] AnalogRX Power: On, Auto. Only if the hardware can switch it.

## 6. Fans

- [x] Auto Control: On, Off.
- [x] Top Fan. BoxPro: skipped with Auto.
- [x] Side Fans (not BoxPro): skipped with Auto.

## 7. Record Option

- [x] Record Mode: Auto, Manual.
- [x] Record Format: MP4, TS.
- [x] Record Bitrate: Normal, 1/4, 1/2, 1.5x, 2x.
- [x] Rate Control: CBR, VBR.
- [x] VBR Quality 0 to 13, VBR Max QP with * at the suggested 40. Both skipped with CBR.
- [x] Record OSD: Video, SRT, Both, Off.
- [x] Naming Scheme: Digits, Date, ELRS.
- [x] Rolling Recording: Off, On.
- [x] Auto DVR Stop Delay: Off, 5 to 30 s.
- [ ] Notes on CBR and VBR, and on the quality scale: left out, the rows fill the page. "(suggested)" stands behind the 40.

## 8. Audio

- [x] Record Audio: Yes, No.
- [x] Audio Source: Mic, Line In, A/V In. Skipped with No.
- [x] Volume Control: DVR Playback 0 to 8, Live Volume 0 to 10, Mic Gain 0 to 7, Line/AV Gain 0 to 7.
- [x] Run Test: DVR, Live, Mic, Line/AV, chosen with the dial. Blocked while recording or while a test runs.
- [x] A running test shows loading, recording or playback, and how far it is.
- [x] Notes about the tests, shorter. Goggles 1 has another one about clicks.

## 9. Startup Scan

- [x] Startup Scan: On, Last, Off.
- [x] Source: Last, HDZero, Analog, AV In, HDMI In, Auto (not Goggles 1).
- [x] Boot to Source: Yes, No.
- [x] Notes on Last, and on the inputs that always load from boot.

## 10. ELRS (with all features)

- [x] Send VTX, VTX Control, Auto Send VTX, VTX Sent OSD (On, Long press, Off), VTX Sent Style (Normal, Subtle).
- [x] Backpack: On, Off. All others are skipped when it is off, and the dial starts here then.
- [x] WiFi and Bind with their state: Click to start, Starting, Binding, Success, Timeout, Cancelled, FAILED, UID.
- [x] What the choice means, in words. The small preview of "VTX SENT" is left out.
- [x] Right button cancels the binding. The binding blocks the page.

## 11. WiFi Module (with all features)

- [x] Page: Basic, Advanced, System.
- [x] Basic: Enable, Mode (Host, Client), SSID, Password, Apply Settings, Back.
- [x] Advanced: DHCP, Address, Netmask, Gateway, DNS, RF Channel, Apply Settings.
- [x] System: Root PW, SSH, Apply Settings.
- [x] The password of the goggles is shown, that of another network is stars. Warning if it is the shared one.
- [x] Invalid Too Short, Invalid Format.
- [x] Rows that the mode does not need are skipped.
- [x] Apply asks first. Leaving drops what was not applied.
- [x] Notes: password rules, address of the live stream.
- [x] Keyboard: dial picks a key, press types it, right button closes, held right button erases.

## 12. Head Tracker

- [x] Page: Tracking, Tilt Alarm.
- [x] Tracking: On, Off. Calibrate, Set Center, Max Angle 0 to 360: skipped when off.
- [x] Alarm: Off, Video, Arm. Set Alarm Angle, with "Updating Angle...".
- [x] Bars for Pan, Tilt and Roll.

## 13. Playback

- [x] Clips with preview, name and star. Marked clips come last. Wraps at both ends.
- [x] Leaves at once if there are no clips.
- [x] Press plays, right button marks, held right button asks to delete.
- [x] Player: play and pause, 5 s steps, position, length, stars, "Bad file", right button hides the bar.

## 14. Storage

- [x] Logging: On, Off.
- [x] Format SD Card, Repair SD Card, Clear DVR Folder. Each asks first.
- [x] Results of format and repair in a message.
- [x] All skipped during self-test, while the app runs from the card, and during the automatic check, with the reason.

## 15. Firmware

- [x] Current Version. Press uses the register files of developers.
- [x] Reset all settings: asks, then wants a restart.
- [x] Update VTX (not BoxPro), Update Goggle, Update ESP32 (with its version).
- [x] Which file, on the row. The question has Cancel and Update. "not found" without files.
- [x] Results: SUCCESS, Verification failed, No firmware found, Failed check connection, Multiple versions, FAILED Nothing was changed, FAILED DO NOT POWER OFF Try again.
- [x] Progress, "WAIT... DO NOT POWER OFF...", and the message after an update.
- [x] Disclaimer, "based on" and the web page.

## 16. Focus Chart

- [x] Full picture. Press or hold goes back.

## 17. Clock

- [x] Year, month, day, hour, minute, second. The day follows the month.
- [x] Format: AM/PM, 24 Hour.
- [x] Set Clock asks first and glows while something is changed.
- [x] The time now, and the note if there is no battery.

## 18. Input

- [x] Roller: None, Switch channel, Change fan speed, Panel Brightness.
- [x] Left short, Left long, Right short, Right long, Right double: 12 actions each.
- [x] Note: video mode only. The one on Toggle source is left out: it named the expansion module, which is wrong on the G2.

## 19. Analog RSSI (not Goggles 1)

- [x] Calibrate RSSI Min, Calibrate RSSI Max, "Complete".
- [x] What to do before each.

## 20. Spectrum (not Goggles 1)

- [x] Range: 5.8G, Wide, Zoom. Step: 2M, 4M, 8M. Peak Hold: On, Off. Reset Peaks.
- [x] Chart with signal and peaks. Strongest signal with channel, MHz and volts.
- [x] Sweep range, step, bins, ms and "slow ADC": go to the log.

## 21. Go Sleep!

- [x] Sleeps when it is opened.
