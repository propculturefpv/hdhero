# Decisions

Newest last. Each can be reversed on its own.

1. **SD fix from Nicholas's fork is not ported.** `9ffa6f7` sets the partition
   type after a format. Ripples already writes a whole new FAT32 partition table
   on each format, which covers the same fault.
2. **Flash that already holds the right firmware is not erased.** The updater
   reads each region first. Most updates here keep RX 77 and VA 198, so they
   erase nothing but the app partition. `needs-hardware`
3. **On the G2 the second VA copy is written and checked before the first is
   erased.** Stock erases both at once. One whole copy now exists at all times.
   Whether the goggles can start from the second copy is not known. `needs-hardware`
4. **The flash chips are read twice before anything is erased.** If read-back
   does not work on real hardware the updater refuses, with nothing changed.
   This adds one extra receiver reset cycle before the update. `needs-hardware`
5. **The app partition is not read back.** `hdz_upgrade_app.sh` writes it, lives
   in the base system, and always reports a failed check. Its handling is kept.
   New: if it is missing, killed or cannot start, that is a failure.
6. **Packages carry an extra file, `hdhero.md5`.** Stock updaters pick files by
   name and ignore it. HD Hero uses it to catch a damaged RX or VA file.
7. **Platform check.** G1 and G2 packages use the same file names inside, so the
   updater looks for the platform name in the app image. Checked against real
   G2 and BoxPro packages built from official source.
8. **Packages are reproducible.** Files are dated by the commit and owned by
   root. `record` and `rtspLive` no longer print their build time.
9. **Commits are not signed.** Git here signs through 1Password, which needs
   someone to approve it. The overnight commits used `commit.gpgsign=false` per
   command; the git configuration was not changed. To sign them all:
   `git rebase --exec 'git commit --amend --no-edit -S' 66dc8f9`
10. **Nothing was ported from official or g2-legacy.** Every G2 change is present
   or solved another way; `docs/upstream-audit.md` has the reasons. The one
   behaviour you might miss: with bay power on Auto, official keeps the module
   on in the menu, and this firmware turns it off.
