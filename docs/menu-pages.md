# Every page of the menu

What each page had before the redesign, taken from the code at `a35189b`. A
page is ticked when the new design has all of it. Rows are in the order of the
dial. "Skipped" means visible, but the dial goes past it.

The order in the list is the order here. G2 has all 21 entries.

## All pages

- Holding the dial goes back to the list, except where a page says otherwise.
- The last row is Back, except where a page says otherwise.
- `leave` runs once, whichever way the pilot goes.

## 1. Scan Now

- [ ] Modes: HDZero, Analog, Auto. Goggles 1 has only "Rescan".
- [ ] Last scan, only if there are results.
- [ ] Progress bar and "Scanning..." while a scan runs. It blocks input.
- [ ] States: Scan Ready, Scanning Done, Scanning Done. No Signals Found, Last scan.
- [ ] Results, strongest first: channel, HDZero (wide or narrow if the bandwidth is Auto) or analog, percent.
- [ ] Dial stops at both ends, does not wrap. Press shows the video.
- [ ] Hold: from the results to the modes, then to the list.
- [ ] G2: note while the built-in receiver borrows the bay, and what choosing an analog result does to the expansion module.
- [ ] Goggles 1 scans at once when opened without results.
- [ ] The scan at the start opens this page by itself, and any button ends it.
- [ ] The last mode is saved.

## 2. Source

- [ ] Auto (not Goggles 1), with the channel and what it is for.
- [ ] HDZero with its channel.
- [ ] Analog: channel, or "Expansion Module" (G2), or signal state (Goggles 1).
- [ ] HDMI In and AV In with signal or no signal.
- [ ] HDZero BW: Wide, Narrow, Auto.
- [ ] Analog Module: Built-in, Expansion (G2).
- [ ] Analog Ratio: 4:3, 16:9.
- [ ] Display Pattern: Normal, Color Bar, Grid, All Black, All White, Boot logo. Only with self-test. Leaving resets it.
- [ ] Note "Analog input requires Expansion Module": wrong on the G2, goes away there.

## 3. Image Setting

- [ ] Opens the panel over the live picture, except with HDMI In, where only the page is shown.
- [ ] Shows Panel, Brightness, Saturation, Contrast, Panel Auto Off (1, 3, 5, 7 min, Never).
- [ ] Panel over the picture: Source (HDZero, Analog), the five above, Back, Reset All, "Loading...".

## 4. OSD

- [ ] OSD Orbit: Off, Min, Max.
- [ ] OSD Mode: 4x3, 16x9. The position preview can change it too.
- [ ] At Startup: Show, Hide, Last.
- [ ] Adjust OSD Elements: opens the preview with Mode, Protocol, Element, Show, Pos-X, Pos-Y, Save, Cancel, Reset.
- [ ] Note: all elements are shown in the preview, 1280x720 canvas, positions per mode, Show shared by both.

## 5. Power

- [ ] Battery: number of cells found. Skipped.
- [ ] Cell Mode: Auto, Manual.
- [ ] Cell Count: slider. Skipped with Auto.
- [ ] Warning Cell Voltage: 2.80 to 4.20.
- [ ] Voltage Calibration: -2.50 to 2.50 V.
- [ ] Display Mode: Total, Cell Avg.
- [ ] Warning Type: Beep, Visual, Both, Gradual.
- [ ] Gradual Start Voltage: skipped unless Gradual.
- [ ] AnalogRX Power: On, Auto. Only if the hardware can switch it.

## 6. Fans

- [ ] Auto Control: On, Off.
- [ ] Top Fan. BoxPro: skipped with Auto.
- [ ] Side Fans (not BoxPro): skipped with Auto.

## 7. Record Option

- [ ] Record Mode: Auto, Manual.
- [ ] Record Format: MP4, TS.
- [ ] Record Bitrate: Normal, 1/4, 1/2, 1.5x, 2x.
- [ ] Rate Control: CBR, VBR.
- [ ] VBR Quality 0 to 13, VBR Max QP with * at the suggested 40. Both skipped with CBR.
- [ ] Record OSD: Video, SRT, Both, Off.
- [ ] Naming Scheme: Digits, Date, ELRS.
- [ ] Rolling Recording: Off, On.
- [ ] Auto DVR Stop Delay: Off, 5 to 30 s.
- [ ] Notes on CBR and VBR, and on the quality scale.

## 8. Audio

- [ ] Record Audio: Yes, No.
- [ ] Audio Source: Mic, Line In, A/V In. Skipped with No.
- [ ] Volume Control: DVR Playback 0 to 8, Live Volume 0 to 10, Mic Gain 0 to 7, Line/AV Gain 0 to 7.
- [ ] Run Test: DVR, Live, Mic, Line/AV, chosen with the dial. Blocked while recording or while a test runs.
- [ ] A running test shows loading, recording or playback, and how far it is.
- [ ] Notes about the tests. Goggles 1 has another one about clicks.

## 9. Startup Scan

- [ ] Startup Scan: On, Last, Off.
- [ ] Source: Last, HDZero, Analog, AV In, HDMI In, Auto (not Goggles 1).
- [ ] Boot to Source: Yes, No.
- [ ] Notes on Last, and on the inputs that always load from boot.

## 10. ELRS (with all features)

- [ ] Send VTX, VTX Control, Auto Send VTX, VTX Sent OSD (On, Long press, Off), VTX Sent Style (Normal, Subtle).
- [ ] Backpack: On, Off. All others are skipped when it is off, and the dial starts here then.
- [ ] WiFi and Bind with their state: Click to start, Starting, Binding, Success, Timeout, Cancelled, FAILED, UID.
- [ ] Preview of "VTX SENT" and what the choice means.
- [ ] Right button cancels the binding. The binding blocks the page.

## 11. WiFi Module (with all features)

- [ ] Page: Basic, Advanced, System.
- [ ] Basic: Enable, Mode (Host, Client), SSID, Password, Apply Settings, Back.
- [ ] Advanced: DHCP, Address, Netmask, Gateway, DNS, RF Channel, Apply Settings.
- [ ] System: Root PW, SSH, Apply Settings.
- [ ] The password of the goggles is shown, that of another network is stars. Warning if it is the shared one.
- [ ] Invalid Too Short, Invalid Format.
- [ ] Rows that the mode does not need are skipped.
- [ ] Apply asks first. Leaving drops what was not applied.
- [ ] Notes: password rules, address of the live stream.
- [ ] Keyboard: dial picks a key, press types it, right button closes, held right button erases.

## 12. Head Tracker

- [ ] Page: Tracking, Tilt Alarm.
- [ ] Tracking: On, Off. Calibrate, Set Center, Max Angle 0 to 360: skipped when off.
- [ ] Alarm: Off, Video, Arm. Set Alarm Angle, with "Updating Angle...".
- [ ] Bars for Pan, Tilt and Roll.

## 13. Playback

- [ ] Clips with preview, name and star. Marked clips come last. Wraps at both ends.
- [ ] Leaves at once if there are no clips.
- [ ] Press plays, right button marks, held right button asks to delete.
- [ ] Player: play and pause, 5 s steps, position, length, stars, "Bad file", right button hides the bar.

## 14. Storage

- [ ] Logging: On, Off.
- [ ] Format SD Card, Repair SD Card, Clear DVR Folder. Each asks first.
- [ ] Results of format and repair in a message.
- [ ] All skipped during self-test, while the app runs from the card, and during the automatic check, with the reason.

## 15. Firmware

- [ ] Current Version. Press uses the register files of developers.
- [ ] Reset all settings: asks, then wants a restart.
- [ ] Update VTX (not BoxPro), Update Goggle, Update ESP32 (with its version).
- [ ] Dialog: which file, Update, Back. "not found" without files.
- [ ] Results: SUCCESS, Verification failed, No firmware found, Failed check connection, Multiple versions, FAILED Nothing was changed, FAILED DO NOT POWER OFF Try again.
- [ ] Progress, "WAIT... DO NOT POWER OFF...", and the message after an update.
- [ ] Disclaimer, "based on" and the web page.

## 16. Focus Chart

- [ ] Full picture. Press or hold goes back.

## 17. Clock

- [ ] Year, month, day, hour, minute, second. The day follows the month.
- [ ] Format: AM/PM, 24 Hour.
- [ ] Set Clock asks first and glows while something is changed.
- [ ] The time now, and the note if there is no battery.

## 18. Input

- [ ] Roller: None, Switch channel, Change fan speed, Panel Brightness.
- [ ] Left short, Left long, Right short, Right long, Right double: 12 actions each.
- [ ] Notes: video mode only, what Toggle source does.

## 19. Analog RSSI (not Goggles 1)

- [ ] Calibrate RSSI Min, Calibrate RSSI Max, "Complete".
- [ ] What to do before each.

## 20. Spectrum (not Goggles 1)

- [ ] Range: 5.8G, Wide, Zoom. Step: 2M, 4M, 8M. Peak Hold: On, Off. Reset Peaks.
- [ ] Chart with signal and peaks. Strongest signal with channel, MHz and volts.
- [ ] Sweep range, step, bins, ms and "slow ADC": go to the log.

## 21. Go Sleep!

- [ ] Sleeps when it is opened.
