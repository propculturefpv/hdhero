# HD Hero's website

The files in `public/`, at <https://hdhero.propculturefpv.com>.

```sh
npx wrangler dev      # try it here
npx wrangler deploy   # from this folder, with the personal login
```

- The pictures come from the emulator with made-up data
  (`test/emulator/discord.py`), 1440 pixels wide.
- The logo is that of `utilities/splash/logo.svg`, and moves as it does on the
  goggles.
- There is no download on it. `NOTICE.md` says what has to be settled first.
- Search engines are told to stay away until then: `x-robots-tag` in
  `public/_headers`.
