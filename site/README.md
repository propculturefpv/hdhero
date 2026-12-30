# HD Hero's website

The files in `public/`, at <https://hdhero.propculturefpv.com>.

```sh
npx wrangler dev      # try it here
npx wrangler deploy   # from this folder, with the personal login
```

- The pictures come from the emulator with simulated data
  (`test/emulator/discord.py`), 1440 pixels wide.
- The logo is that of `utilities/splash/logo.svg`, and moves as it does on the
  goggles.
- `public/download/` has the SD card test only: `sd-test/` from `build.sh dist`,
  with the licenses. The guide names its size, checksum and commit, so change those
  with it. Never put a package to flash there that nobody has flashed.
