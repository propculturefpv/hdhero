#!/bin/sh
# Runs inside a small ARM container: one recorder, one story. Prints what the
# app and the pilot would see, and every call to the media libraries.
#   scenario.sh RECORDER NAME
[ -x "$1" ] || { echo "no recorder at $1"; exit 1; }
mkdir -p /lib /app/confs /mnt/app/log /mnt/extsd /data/confs
cp /t/lib/ld-musl-armhf.so.1 /lib/
cp "$1" /app/record
cp /t/record.conf /app/confs/record.conf
: > /dev/mmcblk0 # Only a file here. The recorder just looks if it is there.
: > /tmp/quiet
CONF=/app/confs/record.conf
CLIPS=/mnt/extsd/DCIM/100HDZRO

set_conf() { # SECTION KEY VALUE
	sed -i "/^\[$1\]/,/^\[/{s/^$2=.*/$2=$3/}" "$CONF"
	sed -n "/^\[$1\]/,/^\[/p" "$CONF" | grep -q "^$2=$3" || sed -i "s/^\[$1\]/[$1]\n$2=$3/" "$CONF"
}
launch() {
	LD_LIBRARY_PATH=/t/lib LD_PRELOAD=/t/lib/libfake.so /app/record "$@" > /tmp/out.log 2>&1 &
	RECORDER=$!
}
status() { tr -d '\0' < /tmp/record.dat; }
wait_for() { # Up to 20 seconds, for a command to succeed. Then give up on it all.
	n=0
	until "$@" > /dev/null 2>&1; do
		n=$((n + 1))
		[ $n -lt 200 ] || { echo "TIMEOUT: $*"; [ ! -d /out ] || cp /tmp/out.log /out/; tail -20 /tmp/out.log; exit 1; }
		sleep 0.1
	done
}
# The recorder writes the status first and then the clip name, or removes it.
# Both have to become right.
status_is() {
	[ "$(status)" = "$1" ] || return 1
	if [ "$1" = 1 ]; then [ -s /tmp/now_recording ]; else [ ! -e /tmp/now_recording ]; fi
}
quiet_is() { [ "$(grep -c "$1" /tmp/quiet)" -ge "$2" ]; }
show() { echo "$1: status $(status), clip '$(cat /tmp/now_recording 2> /dev/null)'"; }
say() { /t/drive say "$1"; }
ready() { # The recorder made its queue, saw the card and looks for commands.
	wait_for test -d "$CLIPS"
	sleep 0.7
}
quit() {
	say 1
	wait $RECORDER
	echo "exit code $?"
}
private_conf() { # N: a config the way the app writes it
	mkdir -p /tmp/hdz-dvr-control/$$
	chmod 700 /tmp/hdz-dvr-control /tmp/hdz-dvr-control/$$
	cp "$CONF" /tmp/hdz-dvr-control/$$/record-$1.conf
	PRIVATE=/tmp/hdz-dvr-control/$$/record-$1.conf
}
record_once() {
	launch
	ready
	say 2
	wait_for status_is 1
	show recording
	wait_for quiet_is video 1
	[ "$1" = silent ] || wait_for quiet_is sound 1
	say 3
	wait_for status_is 0
	show stopped
	quit
}
keep() { # Hand the files to the machine that runs this, which can look inside.
	[ ! -d /out ] || cp -r "$CLIPS"/* /out/ 2> /dev/null
}
files() { (cd /mnt/extsd && find . -type f | sort | while read -r f; do echo "$f $(wc -c < "$f") $(md5sum < "$f" | cut -c1-32)"; done); }

case $2 in
ts-h265) record_once ;;
mp4-h265) set_conf record type mp4; record_once ;;
mp4-h264-vbr)
	set_conf record type mp4; set_conf record audio 0; set_conf record naming 2; set_conf record label heat-7
	set_conf venc h265 0; set_conf venc rc 1; set_conf venc gop 45; record_once silent ;;
ts-h264-date) set_conf record naming 1; set_conf venc h265 0; set_conf aenc bps 96000; record_once ;;
fixed-quality) set_conf venc rc 2; set_conf record audio 0; record_once silent ;;
control)
	launch
	ready
	/t/drive ask 1
	private_conf 1
	/t/drive ask 2 "$PRIVATE"
	show started
	/t/drive ask 2 "$PRIVATE"
	wait_for quiet_is video 1; wait_for quiet_is sound 1
	/t/drive ask 3
	show stopped
	/t/drive ask 2 /app/confs/record.conf
	/t/drive ask 2 /tmp/hdz-dvr-control/$$/record-9.conf
	ln -s "$PRIVATE" /tmp/hdz-dvr-control/$$/record-3.conf
	/t/drive ask 5 /tmp/hdz-dvr-control/$$/record-3.conf
	set_conf record type avi
	private_conf 2
	/t/drive ask 2 "$PRIVATE"
	show refused
	/t/drive ask 6
	say 2; sleep 0.5
	show paused
	quit ;;
no-card)
	echo "0 0 0" > /tmp/card
	launch
	wait_for status_is 3
	show "no card"
	say 2; sleep 1
	show "asked to record"
	echo "1 60000 50000" > /tmp/card
	wait_for status_is 1
	show "card in"
	wait_for quiet_is video 1; wait_for quiet_is sound 1
	echo "0 0 0" > /tmp/card
	wait_for status_is 3
	show "card out"
	quit ;;
full-card)
	echo "1 60000 40" > /tmp/card
	launch
	wait_for status_is 5
	show full
	echo "1 60000 60" > /tmp/card
	say 2
	wait_for status_is 1
	show "room again"
	wait_for quiet_is video 1; wait_for quiet_is sound 1
	echo "1 60000 49" > /tmp/card
	wait_for status_is 5
	show "full again"
	quit ;;
rolling)
	set_conf record rolling 1
	mkdir -p "$CLIPS"
	for n in 01 02 03 04 05 06 07 08 09 10 11 12; do
		echo $n > "$CLIPS/hdz_00$n.ts"; echo $n > "$CLIPS/hdz_00$n.jpg"
		touch -t 2025010100$n "$CLIPS/hdz_00$n.ts"
	done
	mv "$CLIPS/hdz_0002.ts" "$CLIPS/hot_hdz_0002.ts"
	echo mine > "$CLIPS/holiday.mp4"
	echo "1 60000 500" > /tmp/card
	launch
	sleep 1.5
	echo "waiting: $(ls "$CLIPS" | tr '\n' ' ')"
	say 2
	wait_for status_is 1
	wait_for test ! -e "$CLIPS/hdz_0009.ts"
	echo "1 60000 2000" > /tmp/card
	wait_for quiet_is video 1; wait_for quiet_is sound 1
	say 3
	wait_for status_is 0
	quit ;;
card-fails)
	# A card without room, while the free space number says there is plenty.
	mount | grep -q " /mnt/extsd " || echo "needs a small /mnt/extsd"
	export FAKE_FRAMES=100000 FAKE_SIZE=60000 FAKE_SOUNDS=100000
	launch
	ready
	say 2
	wait_for status_is 1
	wait_for grep -q "No space left" /tmp/out.log
	began=$(cut -d. -f1 /proc/uptime)
	wait_for status_is 7
	took=$(($(cut -d. -f1 /proc/uptime) - began))
	[ $took -le 4 ] && echo "noticed in time" || echo "noticed only after $took seconds"
	show "writes fail"
	quit
	[ ! -d /out ] || cp /tmp/out.log /out/
	rm -rf "$CLIPS" ;;
next-file)
	export FAKE_FRAMES=100 FAKE_SIZE=900000 FAKE_SOUNDS=60
	set_conf record size 50
	launch
	ready
	say 2
	wait_for status_is 1
	show first
	wait_for grep -q 0001 /tmp/now_recording
	show second
	wait_for quiet_is video 1; wait_for quiet_is sound 1
	say 3
	wait_for status_is 0
	quit
	keep
	ls "$CLIPS"
	exit ;;
live)
	launch
	ready
	/t/drive watch 5 /tmp/live.txt
	sleep 1
	quit
	cat /tmp/live.txt ;;
sound)
	launch
	ready
	say 7; sleep 0.5
	say 2
	wait_for status_is 1
	wait_for quiet_is video 1; wait_for quiet_is sound 1
	say 3
	wait_for status_is 0
	say 8; sleep 0.3
	quit ;;
save)
	launch
	ready
	say 2
	wait_for status_is 1
	wait_for quiet_is video 1; wait_for quiet_is sound 1
	say 3
	wait_for status_is 0
	say 6; sleep 0.5
	quit
	tr -d ' \t' < "$CONF" ;;
one-only)
	LD_LIBRARY_PATH=/t/lib LD_PRELOAD=/t/lib/libfake.so /app/record -v
	launch
	ready
	LD_LIBRARY_PATH=/t/lib LD_PRELOAD=/t/lib/libfake.so /app/record > /dev/null 2>&1
	echo "second exits with $?"
	tr -d '\0' < /tmp/record.pid | grep -qx "$RECORDER" && echo "the pid is in the file"
	quit ;;
*) echo "no scenario $2"; exit 1 ;;
esac
keep
echo "-- files"; files
echo "-- trace"; cat /mnt/extsd/dvr_dbg.log 2> /dev/null
echo "-- card log"; cat /mnt/app/log/*
echo "-- queues left: $(ipcs -q | grep -c ^0x) memory left: $(ipcs -m | grep -c ^0x)"
# The encoder thread asks for these while the snapshot thread makes its own calls,
# so their place among the others is chance. How many there are is not.
echo "-- key frames asked for"; grep RequestIDR /tmp/calls.log
echo "-- calls"; grep -v RequestIDR /tmp/calls.log
