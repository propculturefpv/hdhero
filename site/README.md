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
- `public/download/` has the SD card tests only: `sd-test/` from `build.sh dist`
  (Goggles 2) and `build.sh dist-boxpro` (Box Pro), with the licenses. The guide
  names their sizes, checksums and commit, so change those with them.
