HD Hero: try it from the SD card, without flashing

1. The app shares its settings with the installed firmware. Write down any setting
   you care about first.
2. Use a FAT32 card. Copy develop.sh, HDZGOGGLE, record, run_record.sh and the
   folder resource to its root. The folder has the logo of the startup screen.
   There must be no HDZERO_*.bin file on the card.
3. Put the card in and switch the goggles on.
4. Open Firmware in the menu. The row "Installed" must say "HD Hero", with the
   version of the installed firmware in brackets. If not, the card was not used.

To go back: switch off, take the card out, switch on.

What this tests: the app and the recorder. That is the menus, OSD, source switching, tuning,
battery and sleep warnings, subtitles, spectrum page, the recorder and its restart
logic, and the logo that moves at startup.

What still comes from the installed firmware: RX and VA (FPGA) firmware, kernel
modules, the rtspLive program (live stream), OSD pictures and fonts, the Wi-Fi and
SSH tools, and all scripts, including the one that updates the goggles.

So:
- Do NOT use Update Goggle, Update VTX or Update ESP32 while running from the
  card. The new app would be driving the old scripts.
- The recorder from the card takes the place of the installed one some seconds
  after the start. If "NOT RECORDING: the recorder does not answer" stays,
  hdhero-console.log says why.
- The live stream has not been tried with an older firmware.
- On the Storage page only Logging can be used. The rest needs the card, which the
  app runs from.
- RX, VA and app are a matched set. If the Firmware page does not show
  "RX 77, VA 198", expect video faults that say nothing about HD Hero.
- Settings are shared with the installed firmware. The app stores new settings
  and replaces the default Wi-Fi password while Wi-Fi is off. The Wi-Fi page
  shows the new one.

hdhero-console.log on the card holds the app's output.
