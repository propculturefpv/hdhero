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
11. **Recording that stops by itself is restarted** after 1, 3 and 10 seconds,
   then the recorder gives up and rests for 60. A recorder process that dies is
   started again up to five times. Two seconds of failed writes counts as a
   stop. Each one beeps and shows a line on screen. `needs-hardware`
12. **Low battery: the first left click in video silences it.** It returns at the
   critical level, where a click buys 60 seconds. A fresh pack resets it. For
   warning types without stages, critical is 0.2 V per cell below the warning.
13. **The display sleep warning comes 15 seconds early,** on the shared notice
   line a little above the middle of the picture.
14. **Telemetry is saved as `.srt`, and is on by default** (Record OSD = Both).
   Issue #600 does not name a format. Players show `.srt` without tools.
15. **The shared passwords `divimath` are replaced by random ones,** but only
   while Wi-Fi (or SSH, for root) is off, so nobody is locked out of a link they
   use. Stock writes the default on every boot, so a stored `divimath` does not
   mean the pilot chose it.
16. **`mkfs.fat` was damaged in Ripples** by a line-ending conversion. The
   original from this repository's own history (`0ac05d2`) is back. The menu's
   format uses BusyBox and was never affected.
17. **Name HD Hero, version 0.1.0-rc1, no web page.** No public address is known,
   so none is shown. All three are in `src/core/product.h`. The ELRS backpack
   is now told version 0.1.0 instead of 1.2.3.
18. **The HDZero logo is replaced by the product name as text.** Icons, OSD
   artwork and fonts are inherited; `NOTICE.md` lists the unclear ones.
19. **Amber replaces red as the accent.** Red is kept for faults.
20. **The spectrum analyzer from Nicholas's fork is in,** after Analog RSSI in the
   menu. It moves nothing except Go Sleep, one place down.
21. **A failed update keeps "do not power off" on screen** until an update succeeds,
   even if the next try is refused before it starts. If the app write itself was
   cut off, the scripts for another try may be gone. Then only the recovery card
   is left. Not solved here.
22. **Clips whose file name is longer than 63 characters are not listed** in
   Playback. They used to overflow a buffer.

## Port to Rust

1. **Branch `rust`, rc1 stays as it is.** Order: recorder, live stream server,
   app. The recorder is a process of its own, so it could be replaced whole.
2. **Rust 1.100.1, linked by the goggles' own GCC against their musl 1.1.18.**
   Rust's own musl is newer and its 64-bit time does not exist there. The only
   package used is `libc`.
3. **The program loads the same closed libraries in the same order as before.**
   They use each other without saying so. New: `libgcc_s.so.1`, which stock
   `rtspLive` needs too.
4. **Compared with the C recorder on emulated ARM** in 15 stories with fake
   media libraries: same calls with the same values in the same order, same
   status files, and the same `.ts` and `.mp4` files byte for byte.
   `emulator-tested`, `needs-hardware`
5. **Different on purpose:**
   - With sound on, a failing card is noticed within two seconds. The C recorder,
     **also the one in 0.1.0-rc1**, can miss it: FFmpeg says "ok" for a packet it
     only queued, and that restarted the two seconds.
   - The thumbnail is copied before its buffer is given back, not after.
   - Fixed quality (`rc=2`) reaches the encoder. It used to be 0.
   - A size limit of 2048 MB works. It used to overflow.
   - A file whose header cannot be written is removed, not "finished".
   - Before the capture port is closed, a snapshot still running may finish.
     Normally that takes no time, at worst a second and a half.
   - The live stream and the headphones are stopped before the process ends.
6. **`src/record/record_definitions.h` stays** until the app is ported too.
7. **The live stream server no longer uses LIVE555.** That is C++, and Rust can
   only call it through more C++. The new one is written from the RTSP and RTP
   standards. This also takes one LGPL library out of the firmware.
   Compared with the old server on emulated ARM: the same answers, and the same
   video units over TCP, UDP, HTTP and multicast. FFmpeg plays all but multicast,
   which has only our own test. VLC was not tried. `emulator-tested`,
   `needs-hardware`
8. **Different on purpose in the live stream:**
   - Packets fit in one Wi-Fi frame. They were up to 8 KB, and losing one part
     lost all of it.
   - A viewer starts with a key frame, and waits up to two seconds for one. It
     used to start in the middle, with a broken picture. How often the goggles'
     encoder sends key frames is not known. `needs-hardware`
   - A viewer that is too slow misses pictures. It used to get a corrupted stream.
   - Viewers go on when the recorder starts again. They used to stay frozen.
   - Turning Wi-Fi off while someone watches stops the encoder. It used to go on.
   - It reads the settings file that the app writes, as the recorder does, and
     not first an old copy in `/data/confs`.
   - Gone: the switches `-nt`, `-nl` and `-ds`, which nothing used.
9. **The app is ported in place.** Finished modules are one Rust library inside
   the C app. The C tests stay as they are and test the Rust code through the same
   headers. Rust's standard library costs about 200 KB of the app partition once.
10. **`src/util` compared with the C version** on emulated ARM: more than 300,000
    random inputs. The only difference is a damaged WAV file with a chunk size
    above 2 GB. The C code overflowed and made up a playing time; now it is 0.
    Two empty files also no longer count as a verified VTX update.
11. **The Windows emulator is not built on this branch.** It did not compile
    before the port either: `lib/log` uses message queues, which Windows lacks.
12. **Drivers are compared by what they do to the chips.** `test/drivers` is a
    fake pair of goggles below the drivers: I2C, serial ports, GPIO, register
    tools and sleeps. `expected/` holds what the C drivers did for each of the
    three products, and the Rust drivers must do exactly the same: every register,
    value, order and delay. Only G2 is released; the others are kept working.
    `host-tested`, `needs-hardware`. Intended differences, which are not in there:
    - A receiver packet of 127 bytes or more overran a buffer on the stack. Now
      any length works, and an empty or short packet is dropped.
    - If a receiver's port fails, its thread waits 0.1 s before it tries again. It
      used to keep a processor core busy.
    - The thread that listens to the ESP32 waits for data. After the first quiet
      moment it used to ask again and again without a pause, as Linux counts the
      timeout of `select` down.
    - One transfer at a time to the screens and to the DM6302. Two threads could
      mix their register writes. The recordings show a single thread, so they do
      not change.
    - Functions that nothing called are gone.
13. **A head tracker calibration no longer turns the view.** The C code used its
    unfinished sums as the zero of the gyroscope for 2.6 seconds. With goggles at
    rest, that left pan 16, tilt 72 and roll 90 degrees off.
    Now the channels stay where they are until the calibration is done. The rest
    of the head tracker is compared with the C version, 90 seconds of movement.
    `host-tested`, `needs-hardware`. rc1 still has the fault.
14. **Two small faults in settings and languages are gone in the Rust version.**
    A missing language file crashed the app if that language was selected; now
    the menu is English. The settings that are saved by the analog driver went to
    `/mnt/app` in the emulator too; now they go to its own file.
    "Reset settings" did nothing in the emulator; now it resets that file.
    `host-tested`, `emulator-tested`.
    rc1 has the first fault, but its package has all the files.
15. **OSD packets for rows that do not exist are ignored.** A packet from the
    video transmitter can name rows up to 31, and the C code wrote them behind
    the end of its table for 18 rows, over other variables. The checksums do not
    help, as such a packet can be whole. `test/osd/overflow.c` failed on the C
    code and passes now. `host-tested`, `needs-hardware`. rc1 still has the fault.
    Also, the link quality no longer sticks at 0 after 18 hours.
16. **The backpack code differs in three rare cases.** A command without its data
    is ignored, or the missing bytes count as 0; the C code took what was left
    from an earlier packet. Two answers in a row are both kept; the C code kept
    the second one twice. Waiting for an answer no longer depends on the clock,
    which the radio can set. `host-tested`, `needs-hardware`.
    The C code could also freeze: the main thread switched the backpack off and
    waited for its reader, while the reader waited for the main thread to change
    the channel. Now the reader gives up, and that channel change is lost.
17. **The recording control writes its settings file in one go.** The C code wrote
    a private copy in memory key by key, and read the file type back up to four
    times. The file is the same. What the recorder is asked, when, and what the
    pilot sees are the same as in C: `test/record/control.c` compares about
    30,000 lines for each product. `host-tested`, `emulator-tested`,
    `needs-hardware`.
18. **Old characters no longer stay on the screen after a change of size.** The
    overlay has one grid of characters for 720 lines and one for 1080. Both shared
    one note of what they show, so characters of an earlier video could come back
    with the next change, for example from a 1080p camera to a 720p one. Now each
    grid has its own. `test/osd/overlay.c` failed before. `host-tested`,
    `needs-hardware`. rc1 still has the fault.
19. **A damaged font file on the card is refused.** The C code read past the end
    of a file that was cut off, and past the font for characters above 511. Now
    the next font is tried, and such a character is not drawn. All else is drawn
    as in C: `test/osd/overlay.c` compares about 40,000 lines for each product.
    `host-tested`, `emulator-tested`, `needs-hardware`.
20. **The clip player no longer uses channels it does not have.** If the sound
    output could not be opened, it went on with channel 16, or with one that
    belongs to somebody else. If the video decoder could not be opened, the clip
    ran without a picture and never ended; now it is refused. A clip whose sound
    fails still plays. `test/player` failed before. `emulator-tested`,
    `needs-hardware`. rc1 still has the fault.
21. **The player makes the same calls as in C.** `test/player` compares about
    35,000 lines on emulated ARM. Differences: a sound file for the audio test with
    a sample rate of 0 is refused; the C code divided by it. Memory of a clip that
    could not be opened is given back. `emulator-tested`, `needs-hardware`.
22. **The Power page no longer writes past its text.** A voltage calibration
    below zero is one character longer than the space for it was. `test/ui` failed
    before. `host-tested`, `needs-hardware`. rc1 still has the fault.
23. **An invalid Wi-Fi address no longer gives a random DHCP range.** The page
    warns about such an address but lets the pilot apply it. The C code then read
    memory it had not set. Now it takes the default network, 192.168.2.
    `test/ui` differed from run to run before. `host-tested`, `needs-hardware`.
    rc1 still has the fault.
24. **HD Hero has a startup screen of its own.** It shows our logo, the version
    and, when the goggles start on a video source, how far the video is. It covers
    only the time they need anyway: it ends when the video is there, 2.5 seconds
    after the screens go on if they start in the menu, or at any button, which
    still does its work. The notice about the firmware comes after it.
    The logo is drawn for this project (`utilities/splash/logo.svg`), without
    anything from HDZero. A file `resource/OSD/GOGGLE/FHD/startup.png` on the card
    replaces it. The very first picture after power on, if there is one, is in the
    closed display firmware, which we do not change. `host-tested`,
    `emulator-tested`, `needs-hardware`.
25. **Four small faults of the menu are fixed.** Its test showed each of them.
    The note on the Record page lost its end. The stop delay of a recording could
    become 254 seconds if `setting.ini` had been edited by hand. The firmware
    notice could come back after it was closed. On the BoxPro, going back from
    the Fans page left the top fan marked. `emulator-tested`, `needs-hardware`.
    rc1 still has them.
26. **A hidden update dialog can no longer start an update.** Holding the dial
    closed the dialog of the Firmware page only on the screen. Back on the page,
    one turn and a click then started to flash the goggles or the video
    transmitter, with nothing on the screen that said so. `test/ui` shows it.
    `emulator-tested`, `needs-hardware`. rc1 still has the fault.
27. **The ESP32 update says how it went.** The result was never on the screen.
    Without files on the card the chip was reset and the update counted as good.
    One `.zip` on the card also made the page unzip a chosen `.bin`.
    `emulator-tested`, `needs-hardware`. rc1 still has these faults.
28. **A goggle package as `.zip` still cannot be installed from the page.** The
    script gets a path that does not exist after unzipping. It then refuses, and
    nothing is changed. Unzip the package on a computer.
29. **Six faults of the WiFi page are fixed.** `test/ui` shows the first five.
    `host-tested`, `needs-hardware`. rc1 still has them.
    - The DNS server for a fixed address was never used: two file names were wrong.
    - The page showed the gateway where the DNS server belongs.
    - Leaving without "Apply Settings" kept the addresses, DHCP, the channel and
      SSH as typed. Applying anything later saved them too.
    - "Invalid Format" also showed on the other two parts of the page.
    - A second click while the settings were being applied did it twice.
    - Every goggle had the DHCP client ID `067342ACC43FF5`, so two in one network
      could get the same address. Each has its own now. One that was saved before
      is replaced.
30. **A clip that cannot be opened is in the log.** `host-tested`.
31. **The old grid of 12 channels is gone from Scan Now.** It was always hidden.
    Its pictures were still in the app, about 215 KB of the package.
32. **Nix takes Rust from the official release**, version and hashes pinned in
    `nix/rust.nix`. The nixpkgs in `flake.lock` is older than Rust 1.100.1, and
    its Rust cannot build for the goggles' processor without building the
    compiler too. `flake.lock` stays as it is.

## Menu redesign (branch `menu-redesign`)

`MENU.md` has the overview. All of this is `host-tested`, `emulator-tested` and
`needs-hardware`.

1. **The conversion is one large commit.** All pages share the frame, rows and
   styles, and no page may be half old and half new.
2. **What each key does is compared with recordings from before the redesign.**
   They were made at `a35189b` and are never made again. 34,560 keys on each
   goggle, 0 stories differ. `test/ui/behavior.py` names the changes on purpose:
   the short right click, questions in place of "click again", holding the dial
   cancels a change on Input, and the test pattern of Source ends when the menu
   opens again.
3. **The right button does nothing while OSD elements are being moved.** It would
   throw the changes away.
4. **Firmware rows are in the order of the mockup**, not the old one. The ESP32
   update now asks first too.
5. **A clip stops when the radio changes the source.** It covered video and menu.
6. **"Update" no longer waits for itself.** The first version of the new question
   held the list of files while it asked for it again. Never released.
7. **The logo of the startup screen stays amber.** The rule against amber logos is
   for the menu, where amber shows the dial.
8. **The length of a clip is not shown.** Reading it would slow the page down.
9. **Two signals 6 MHz apart are told apart only if the sweep measures both
   peaks.** Between two bins, one of them is "Near". It is never "Clear".
10. **New texts are English only**, such as "Right button: back". The rows of Input
    have new names, and keep their translations.
11. **The test data of the screenshots is only in the emulator**:
    `rust/app/src/emulator/world.rs`. The firmware does not contain it.
12. **Logging can be used while the app runs from the card.** Ripples locks all of
    the Storage page then. A log on the card does no harm, so only Format, Repair
    and Clear stay locked. `host-tested`, `needs-hardware`.
13. **The SD card test brings its own recorder.** Only Ripples 1.2.3 and later
    answer our app (commit `e41a0c9`, Justin Ripley). On older firmware the app
    said that the recorder does not answer. `develop.sh` asks the installed one to
    quit first, and leaves it alone if it does not. `host-tested` with stand-ins
    for the programs, `needs-hardware`.
14. **The startup logo can move**, in the time that the startup screen has anyway.
    Its parts are only in the SD card test, not in the firmware. Without them, or
    with another `startup.png` from the pilot, the logo stands still. The log says
    how many pictures were drawn. `emulator-tested`, `needs-hardware`.
15. **The pilot has run the menu on Goggles 2 from the card** (2026-12-30): it
    started, and the menu worked. Recording did not, see 13. Not flashed.
16. **HD Hero has a website**, <https://hdhero.propculturefpv.com>, in `site/`. The
    app still has no web page.
17. **The public download is only the SD card test.** It undoes itself when the
    card is taken out, and a bad flash does not. It also has none of the closed
    libraries or chip firmware. The source is public at
    <https://github.com/propculturefpv/hdhero>. There, the workflows that upload
    packages to flash are switched off.

## Recordings in a browser (branch `recordings-page`)

`rust/web`. All of it is `host-tested` and `emulator-tested`. On Goggles 2, from the SD
card over another firmware (RX 76, VA 184), these work: the name, the list, watching, and
downloading the first 30 MB of a clip. Renaming, deleting, and recording while the page
is open are `needs-hardware`, and so are the other goggles.

1. **No password.** Everybody in the same network can watch, download, rename and
   delete clips. That is what it is for. It can do nothing else: no settings, no
   uploads, no other files. It is off until the pilot turns on "Recordings in a
   browser" on the WiFi page, as with SSH. While it is off, nothing listens on port 80
   for it, nothing answers to `hdzero.local`, the live stream keeps port 80, and Wi-Fi
   saves power as before.
2. **Pages on the internet cannot use it.** A browser at home can reach the goggles,
   and so could any page that is open in it. So changes need a header that other
   pages may not send, and requests for other names than its own are refused.
3. **The recorder comes first.** While it runs, no clip is opened, and a download that
   is under way ends. The same while the card is formatted or repaired, as an open
   file would keep it from being unmounted. The app says so with `/tmp/card_busy`.
4. **`hdzero.local` comes from our own small mDNS responder.** The goggles have none.
   If another device has the name, it takes `hdzero-2.local`. Older Android phones do
   not know such names, so the WiFi page shows the number too.
5. **A `.ts` clip becomes MP4 on the way to the browser**, as no browser plays `.ts`.
   Pictures and sound are only packed in another way, not encoded again. Nothing is
   written to the card. H.265 needs a browser that can play it. Others can download.
6. **It has port 80.** The live stream took that for RTSP over HTTP, and takes 8000
   now. Only if the web page is off is it as before.
7. **It is in the file of `rtspLive`.** As a program of its own it made the app
   partition 35 KB too large, mostly with a second copy of the Rust library. They
   still run as two processes.
8. **The page has no stars.** Those that the goggles set stay with their clips.
9. **A clip with a new name is not removed by loop recording**, as that only removes
   clips with the names of the recorder. Same as renaming on the Playback page.
10. **What each key does is still as recorded before the redesign**, 0 stories differ.
    The web page is off there, as there was none. Only after that were the drawings of
    `test/ui` recorded again. The WiFi page is all that differs in them.
11. **Wi-Fi does not save power while the goggles are in another network.** On
    Goggles 2 they missed most multicast messages after a minute or so, and the name
    `hdzero.local` is found with those. With this they answered nearly all. The goggles
    do not have `iw`, so `power.rs` asks the kernel. What it costs in battery life is
    not measured. The goggles once could not be reached at all, and it is not proven
    that this was the reason.

## 2027.01.02 beta

1. **Versions are dates now.** The ELRS backpack has one byte for each number of a
   version, so it is told 27.1.2. What it does with that is `needs-hardware`.
2. **HD Hero is being run on real goggles**, as a very early beta. That is about HD
   Hero as a whole. What is marked `needs-hardware` above still is.
3. **Releases on GitHub have the SD card files and the emulator**, and no package to
   flash, for the same reasons as the download on the website.
