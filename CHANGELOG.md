# Changelog

HD Hero is a very early beta. Expect rough edges, and tell us about them in the
[Prop Culture Discord](https://discord.gg/tNTTPzkrra).

Versions are now dates.

## 2027.01.02 beta

### New

- **Recordings in a browser.** Watch, download, rename or delete your clips on a phone
  or computer. Thank you, [@pluggedinn](https://github.com/pluggedinn), for building
  this. It is HD Hero's first outside contribution, and we're so glad it's yours.
  ([#1](https://github.com/propculturefpv/hdhero/pull/1))

  It is off until you turn it on. Open WiFi Module, go to the System part, set
  "Recordings in a browser" to On, and apply. Then open `http://hdzero.local` on the
  same network.

  There is no password. While it is on, anyone on the same network can delete clips.
- **The WiFi page shows the address** of the goggles as soon as they have one.

### Good to know

- While the browser page is on, RTSP over HTTP moves from port 80 to port 8000. The
  usual live stream address stays the same.
- While the browser page is on and the goggles are on another network, Wi-Fi does not
  save power, so that `hdzero.local` can be found. The effect on battery life is not
  measured.
- The SD card has a new file, `rtspLive`. Copy everything from the download to your
  card, not only the app.

## 0.1.0-rc1

The first beta, for the SD card.
