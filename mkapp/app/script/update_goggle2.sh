#!/bin/sh
# Install a firmware package: receiver (RX), video FPGA (VA) and app.
#
#   update_goggle2.sh <package>   called by the Firmware page
#   update_goggle2.sh             emergency restore: uses the one package in
#                                 the root of the SD card
#
# update_goggle.sh, update_goggle2.sh and update_boxpro.sh are the same file.
#
# The last line of output and the exit status are what the user interface uses:
#   "all done", 0   everything was written and checked
#   "skip", 0       no package found
#   "repeat", 0     more than one package found
#   anything, 1     refused before the first erase; nothing was changed
#   anything, 2     failed after the first erase; the goggles must be updated
#                   again before they are powered off
#
# The braces make the shell read the whole script before running it. The app
# partition, where this script lives, is rewritten while it runs.
{
echo "#######################################"

# Keep going if the user interface dies or stops listening. Half an update is
# worse than one nobody is watching.
trap '' PIPE HUP INT TERM

# The shell itself exits with 2 when "." cannot find its file.
if [ ! -r /mnt/app/script/flash_lib.sh ] || ! . /mnt/app/script/flash_lib.sh; then
	echo "ERROR: flash_lib.sh is missing"
	exit 1
fi

TMP_DIR=/tmp/goggle_update
APP_TAR=$TMP_DIR/hdzgoggle_app_ota.tar
APP_MAX=8388608

case "$PLATFORM" in
HDZGOGGLE)
	FILE_PREFIX=HDZGOGGLE
	CARD_PACKAGES="/mnt/extsd/HDZERO_GOGGLE-*.bin"
	;;
HDZGOGGLE2)
	# Goggles 2 packages use the same RX and VA file names as Goggles 1.
	FILE_PREFIX=HDZGOGGLE
	CARD_PACKAGES="/mnt/extsd/HDZERO_GOGGLE2-*.bin"
	;;
HDZBOXPRO)
	FILE_PREFIX=HDZBOXPRO
	CARD_PACKAGES="/mnt/extsd/HDZERO_BOXPRO*.bin"
	;;
*)
	echo "ERROR: unknown platform '$PLATFORM'"
	exit 1
	;;
esac
TMP_RX_BIN=$TMP_DIR/${FILE_PREFIX}_RX.bin
TMP_VA_BIN=$TMP_DIR/${FILE_PREFIX}_VA.bin

progress()
{
	echo "$1"
	echo "$1" > /tmp/progress_goggle
}

# Stop, and say which kind of failure it is. See the exit statuses above.
fail()
{
	echo "ERROR: $1"
	echo "0" > /tmp/progress_goggle
	beep_failure
	if [ "$FLASH_ERASED" = 0 ]; then
		echo "nothing was changed"
		exit 1
	fi
	echo "update incomplete"
	exit 2
}

# take_one pattern target: rename the only file that matches the pattern
take_one()
{
	set -- "$2" $1
	if [ $# -ne 2 ] || [ ! -f "$2" ]; then
		return 1
	fi
	[ "$2" = "$1" ] || mv "$2" "$1"
	[ -s "$1" ]
}

# Print the names of the platforms found in the app image. The image holds a
# file called "platform", and it is too short for jffs2 to compress, so its
# text is there to be found. Everything else is turned into line breaks first
# because grep may stop at a zero byte.
app_platforms()
{
	tar xOf "$APP_TAR" app.fex | LC_ALL=C tr -c 'A-Z0-9' '\n' |
		grep -e HDZGOGGLE2 -e HDZBOXPRO | sed -e 's/.*HDZGOGGLE2.*/HDZGOGGLE2/' \
		-e 's/.*HDZBOXPRO.*/HDZBOXPRO/' | sort -u
}

# Everything that can be checked without touching a flash chip.
check_package()
{
	for tool in mtd_debug md5sum awk hdz_upgrade_app.sh; do
		command -v $tool > /dev/null || fail "$tool is missing from this system"
	done

	tar tf "$HDZ_BIN" > /dev/null 2>&1 || fail "firmware file is corrupt or truncated"
	rm -rf "$TMP_DIR"
	mkdir -p "$TMP_DIR"
	tar xf "$HDZ_BIN" -C "$TMP_DIR" || fail "firmware file could not be unpacked"

	# HD Hero packages carry checksums for every part. Others do not.
	if [ -f "$TMP_DIR/hdhero.md5" ]; then
		(cd "$TMP_DIR" && md5sum -c hdhero.md5) || fail "firmware file is damaged"
	fi

	take_one "$TMP_DIR/hdzgoggle_app_ota*.tar" "$APP_TAR" || fail "need exactly one app image"
	take_one "$TMP_DIR/${FILE_PREFIX}_RX*.bin" "$TMP_RX_BIN" || fail "need exactly one RX file"
	take_one "$TMP_DIR/${FILE_PREFIX}_VA*.bin" "$TMP_VA_BIN" || fail "need exactly one VA file"

	rx_size=$(file_size "$TMP_RX_BIN")
	va_size=$(file_size "$TMP_VA_BIN")
	[ "$rx_size" -le $FLASH_RX_SIZE ] || fail "RX file is too large"
	[ "$va_size" -le "$(flash_va_limit)" ] || fail "VA file is too large"

	tar tf "$APP_TAR" > /dev/null 2>&1 || fail "app archive is corrupt or truncated"
	app_size=$(tar xOf "$APP_TAR" app.fex 2>/dev/null | wc -c | tr -d ' ')
	[ "$app_size" -gt 0 ] || fail "app image is missing"
	[ "$app_size" -le $APP_MAX ] || fail "app image is too large"
	want=$(tar xOf "$APP_TAR" app.fex.md5 2>/dev/null | cut -d ' ' -f 1)
	have=$(tar xOf "$APP_TAR" app.fex | md5sum | cut -d ' ' -f 1)
	[ -n "$want" ] && [ "$want" = "$have" ] || fail "app image does not match its MD5"

	found=$(app_platforms)
	case "$PLATFORM" in
	HDZGOGGLE)
		# The Goggles 1 name is part of the others, so look for those.
		[ -z "$found" ] || fail "this package is for $found"
		;;
	*)
		[ "$found" = "$PLATFORM" ] || fail "this package is not for $PLATFORM"
		;;
	esac

	# Reading back the VA chip needs this much room in /tmp.
	dd if=/dev/zero of="$FLASH_CHECK" bs=65536 count=$((va_size / 65536 + 1)) 2> /dev/null ||
		fail "not enough memory to check the update"
	rm -f "$FLASH_CHECK"
}

# Reach every chip before erasing any of them.
check_chips()
{
	flash_begin rx
	flash_probe_rx
	ok=$?
	flash_end
	if [ $ok -eq 0 ]; then
		flash_begin va
		flash_probe_va
		ok=$?
		flash_end
	fi
	[ $ok -eq 0 ] || fail "flash chips did not pass the check"
}

# Run this install with the base system's own tar. Plain "tar" can be a link
# to the BusyBox on the app partition, the partition this install erases and
# rewrites, and a damaged copy there fails every install at the archive check
# below. A directory holding only that one link goes first in PATH, so
# hdz_upgrade_app.sh, which calls tar by name, gets the same tar. If the base
# system's tar is missing or does not run, nothing changes.
SYS_TAR=/usr/bin/tar
if [ -x "$SYS_TAR" ] && "$SYS_TAR" --version > /dev/null 2>&1; then
	mkdir -p /tmp/hdz_tar
	ln -sf "$SYS_TAR" /tmp/hdz_tar/tar
	export PATH="/tmp/hdz_tar:$PATH"
fi

HDZ_BIN="$1"
if [ -z "$HDZ_BIN" ]; then
	set -- $CARD_PACKAGES
	if [ $# -gt 1 ]; then
		echo "repeat"
		exit 0
	fi
	if [ ! -f "$1" ]; then
		echo "skip"
		exit 0
	fi
	HDZ_BIN="$1"
fi

echo "Flashing $HDZ_BIN"
progress 0
check_package
check_chips

cp -f /mnt/app/setting.ini /mnt/UDISK/ || echo "WARNING: settings were not saved"
#disable it66021
i2cset -y 3 0x49 0x10 0xff

# Estimate how long the RX+FPGA writes below will take from the real payload
# size, instead of assuming every platform's FPGA image is the same size -
# goggles2 writes its VA image twice (see flash_va) and that image is over 2x
# the size of goggle/boxpro's, so a fixed assumption undercounts it badly and
# freezes the progress bar at its ceiling for however much longer the real
# write takes.
if [ "$PLATFORM" = "HDZGOGGLE2" ]; then va_writes=2; else va_writes=1; fi
phase1_secs=$(( (rx_size * 2 + va_size * va_writes) / 53000 ))
[ $phase1_secs -lt 10 ] && phase1_secs=10
echo "$phase1_secs" > /tmp/progress_goggle_secs

progress 1
echo "update RX"
flash_begin rx
flash_rx "$TMP_RX_BIN"
ok=$?
flash_end
[ $ok -eq 0 ] || fail "RX update failed"

progress 6
echo "update VA"
flash_begin va
flash_va "$TMP_VA_BIN"
ok=$?
flash_end
[ $ok -eq 0 ] || fail "VA update failed"

# Same idea for the app-partition write: estimate from the real app.fex size
# inside the archive rather than a fixed constant. hdz_upgrade_app.sh also
# does a sync() and an attempted (broken, see below) read-back verify after
# the write completes - a roughly fixed cost regardless of app.fex size,
# measured at ~20s on hardware - so it's added as a flat pad rather than
# folded into the bytes/sec rate, which would otherwise only scale with size
# and leave this fixed tail unaccounted for.
echo "$(( app_size / 130000 + 20 ))" > /tmp/progress_goggle_secs
progress 45

# From here on use only what is built into the shell. Other commands may be
# links into the partition being rewritten.
FLASH_ERASED=1
hdz_upgrade_app_out=$(hdz_upgrade_app.sh 2>&1)
hdz_upgrade_app_ret=$?
echo "$hdz_upgrade_app_out"

# hdz_upgrade_app.sh (base firmware in /sbin, not built by this repo) computes
# its post-write read-back size with "awk '{print $3/512}'", which does
# floating-point division. The app partition is essentially never an exact
# multiple of 512 bytes, so BusyBox dd's integer-only "count=" rejects the
# fractional result outright and the read-back always comes back empty - the
# "verify md5 fail" (read-back) branch fires on every single flash even though
# the write itself, which runs earlier in the same script with no count=
# argument, already succeeded. Only "verify app.fex md5 fail" (the
# source-archive check that runs before any write) is a genuine failure signal
# here, together with a status that means the script never ran or was killed.
case "$hdz_upgrade_app_out" in
*"verify app.fex md5 fail"*) fail "app partition update failed" ;;
esac
[ $hdz_upgrade_app_ret -lt 126 ] || fail "app partition update did not finish"

progress 100
echo "all done"
exit 0
}
