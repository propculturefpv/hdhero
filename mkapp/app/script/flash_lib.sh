#!/bin/sh
# Checked writes to the receiver (RX) and video FPGA (VA) flash chips.
# Sourced by update_goggle*.sh, update_boxpro.sh and write_flashes.sh.
#
# Rules this file keeps:
#   - a region that already holds the right bytes is never erased
#   - every erase and write is checked on its own, then read back and compared
#   - a failed region is retried FLASH_TRIES times, then reported as a failure
#   - on the Goggles 2 the two VA copies are replaced one at a time, so one
#     complete copy is on the chip at every moment
#
# These functions stay in memory once sourced. They must not read anything
# from /mnt/app after an update starts, because the update rewrites it.

FLASH_TRIES=3
FLASH_ERASED=0		# set to 1 just before the first erase
FLASH_CHECK=/tmp/hdz_flash_check.bin
FLASH_RX_SIZE=1048576	# mtd8 and mtd9
FLASH_VA_SIZE=16777216	# mtd10
FLASH_VA_SLOT=8388608	# Goggles 2: start of the second VA copy

PLATFORM="$(cat /mnt/app/platform)"

gpio_export()
{
	for n in 224 228 258 131; do
		if [ ! -f /sys/class/gpio/gpio$n/direction ]; then
			echo "$n" > /sys/class/gpio/export
		fi
	done
	for n in 224 228 258 131; do
		echo "out" > /sys/class/gpio/gpio$n/direction
	done
}

beep()
{
	echo "1" > /sys/class/gpio/gpio131/value
	sleep "${1:-1}"
	echo "0" > /sys/class/gpio/gpio131/value
}

beep_success()
{
	beep 0.1
	sleep 0.5
	beep 0.05
	sleep 1
}

beep_failure()
{
	beep 1
	sleep 0.5
	beep 1
	sleep 0.5
	beep 0.05
	sleep 1
}

gpio_set_reset()
{
	echo "0" > /sys/class/gpio/gpio224/value
	echo "1" > /sys/class/gpio/gpio228/value
}

gpio_clear_reset()
{
	echo "1" > /sys/class/gpio/gpio224/value
	echo "0" > /sys/class/gpio/gpio228/value
}

disconnect_fpga_flash()
{
	echo "1" > /sys/class/gpio/gpio258/value
}

# flash_begin rx|va: hold the receivers in reset and load the flash driver.
# insmod's own status is not used: it also fails when the driver is already
# loaded. flash_probe finds out whether the chips can really be reached.
flash_begin()
{
	gpio_export
	gpio_set_reset
	[ "$1" = "va" ] && disconnect_fpga_flash
	sleep 1
	insmod /mnt/app/ko/w25q128.ko
}

flash_end()
{
	rm -f "$FLASH_CHECK"
	gpio_clear_reset
	sleep 1
	rmmod /mnt/app/ko/w25q128.ko
}

file_size()
{
	wc -c < "$1" | tr -d ' '
}

file_md5()
{
	md5sum "$1" | cut -d ' ' -f 1
}

# flash_read_md5 dev offset size: print the MD5 of what the chip holds
flash_read_md5()
{
	rm -f "$FLASH_CHECK"
	mtd_debug read "$1" "$2" "$3" "$FLASH_CHECK" > /dev/null || return 1
	[ "$(file_size "$FLASH_CHECK")" = "$3" ] || return 1
	file_md5 "$FLASH_CHECK"
}

# flash_probe dev size: the chip is present, has the expected size, and gives
# the same answer when read twice. Without that a read-back proves nothing.
flash_probe()
{
	size=$(mtd_debug info "$1" | awk '$1 == "mtd.size" { print $3 }')
	if [ "$size" != "$2" ]; then
		echo "ERROR: $1 size is '$size', expected $2"
		return 1
	fi
	first=$(flash_read_md5 "$1" 0 65536) && second=$(flash_read_md5 "$1" 0 65536) || first=
	if [ -z "$first" ] || [ "$first" != "$second" ]; then
		echo "ERROR: $1 cannot be read reliably"
		return 1
	fi
}

# flash_region dev offset erase-size file
flash_region()
{
	size=$(file_size "$4")
	want=$(file_md5 "$4")
	if [ "${size:-0}" -eq 0 ] || [ "$size" -gt "$3" ] || [ -z "$want" ]; then
		echo "ERROR: $4 is empty, unreadable or too large for $1 - not erasing"
		return 1
	fi
	if ! have=$(flash_read_md5 "$1" "$2" "$size"); then
		echo "ERROR: cannot read $1 at $2 - not erasing"
		return 1
	fi
	if [ "$have" = "$want" ]; then
		echo "$1 at $2 already holds this firmware"
		return 0
	fi
	try=1
	while [ $try -le $FLASH_TRIES ]; do
		echo "$1 at $2: writing $size bytes, try $try of $FLASH_TRIES"
		FLASH_ERASED=1
		if ! mtd_debug erase "$1" "$2" "$3"; then
			echo "ERROR: erase failed on $1 at $2"
		elif ! mtd_debug write "$1" "$2" "$size" "$4"; then
			echo "ERROR: write failed on $1 at $2"
		elif ! have=$(flash_read_md5 "$1" "$2" "$size"); then
			echo "ERROR: read-back failed on $1 at $2"
		elif [ "$have" != "$want" ]; then
			echo "ERROR: $1 at $2 holds $have, expected $want"
		else
			echo "$1 at $2 verified"
			return 0
		fi
		try=$((try + 1))
	done
	echo "ERROR: giving up on $1 at $2"
	return 1
}

flash_probe_rx()
{
	flash_probe /dev/mtd8 $FLASH_RX_SIZE && flash_probe /dev/mtd9 $FLASH_RX_SIZE
}

flash_probe_va()
{
	flash_probe /dev/mtd10 $FLASH_VA_SIZE
}

# The largest VA image this model can hold.
flash_va_limit()
{
	if [ "$PLATFORM" = "HDZGOGGLE2" ]; then
		echo $FLASH_VA_SLOT
	else
		echo $FLASH_VA_SIZE
	fi
}

flash_rx()
{
	flash_region /dev/mtd8 0 $FLASH_RX_SIZE "$1" || return 1
	sleep 1
	flash_region /dev/mtd9 0 $FLASH_RX_SIZE "$1"
}

flash_va()
{
	if [ "$PLATFORM" = "HDZGOGGLE2" ]; then
		flash_region /dev/mtd10 $FLASH_VA_SLOT $FLASH_VA_SLOT "$1" || return 1
		flash_region /dev/mtd10 0 $FLASH_VA_SLOT "$1"
	else
		flash_region /dev/mtd10 0 $FLASH_VA_SIZE "$1"
	fi
}
