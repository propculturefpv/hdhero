HD Hero beta for the HDZero Box Pro, from the SD card

Nothing is flashed. This card is only for the Box Pro. In other HDZero goggles,
the installed firmware starts instead.

1. HD Hero shares its settings with the installed firmware. Write down any setting
   you care about first.
2. Use a FAT32 card. Copy everything here to its root, not into a folder. There
   must be no HDZERO_*.bin file on the card.
3. Put the card in and switch the goggles on.
4. Open Firmware in the menu. The row "Installed" must say "HD Hero", with the
   version of the installed firmware in brackets. If not, the card was not used.

To go back: switch off, take the card out, switch on.

While it runs from the card:
- Do NOT use Update Goggle or Update ESP32. They belong to the
  installed firmware.
- Leave the card in until the goggles are off.
- On the Storage page only Logging can be used. The rest needs the card, which
  HD Hero runs from.
- HD Hero goes with RX 77 and VA 211. The Firmware page shows yours. With others,
  the video can have faults.
- If Wi-Fi still has the password that all goggles come with, it gets one of its
  own. The Wi-Fi page shows it.
- A browser in the same network can show the recordings at http://hdzero.local. This
  is off until you turn on "Recordings in a browser" on the Wi-Fi page, in the part
  System. It has no password: anyone on that network can delete clips.
- The recorder from the card starts some seconds after the goggles do.

HDZGOGGLE.log (with Logging on) and hdhero-console.log on the card help to find a
fault. Feedback is welcome in the Prop Culture Discord:
https://discord.gg/tNTTPzkrra
