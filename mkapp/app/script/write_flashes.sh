#!/bin/sh
# At boot, write bare RX and VA files found in the root of the SD card.
# A file is removed from the card only when every copy of it was written and
# read back correctly, and never while DONOTREMOVE.txt is on the card.

. /mnt/app/script/flash_lib.sh || exit 1

FILE_PREFIX=$PLATFORM
if [ "$PLATFORM" = "HDZGOGGLE2" ]; then
	# Goggles 2 uses the same RX and VA file names as Goggles 1.
	FILE_PREFIX=HDZGOGGLE
fi
VAbin=/mnt/extsd/${FILE_PREFIX}_VA.bin
RXbin=/mnt/extsd/${FILE_PREFIX}_RX.bin

# check_file file max-size
check_file()
{
	if [ ! -s "$1" ] || [ "$(file_size "$1")" -gt "$2" ]; then
		echo "ERROR: $1 is empty or too large - not flashing"
		return 1
	fi
}

# finish status file
finish()
{
	if [ "$1" -ne 0 ]; then
		echo "ERROR: $2 was not written; it stays on the card"
		beep_failure
		return
	fi
	beep_success
	if [ ! -f /mnt/extsd/DONOTREMOVE.txt ]; then
		rm -f "$2"
	fi
}

echo "<<<<-------------------------------------------------------------------->>>>"

if [ -e "$VAbin" ] || [ -e "$RXbin" ]; then
	gpio_export
	beep 1
fi

if [ -e "$VAbin" ]; then
	echo "find VA update file, start update"
	touch /tmp/update.ing
	if check_file "$VAbin" "$(flash_va_limit)"; then
		flash_begin va
		flash_probe_va && flash_va "$VAbin"
		status=$?
		flash_end
	else
		status=1
	fi
	rm -f /tmp/update.ing
	finish $status "$VAbin"
else
	echo "no VA update file,skip"
fi

if [ -e "$RXbin" ]; then
	echo "find RX update file, start update"
	if check_file "$RXbin" $FLASH_RX_SIZE; then
		flash_begin rx
		flash_probe_rx && flash_rx "$RXbin"
		status=$?
		flash_end
	else
		status=1
	fi
	finish $status "$RXbin"
else
	echo "no RX update file,skip"
fi

echo "<<<<-------------------------------------------------------------------->>>>"
