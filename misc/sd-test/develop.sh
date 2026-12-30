#!/bin/sh
# The goggles run this at startup when it is in the root of the SD card.
# It starts the app and the recorder from the card. Nothing on the goggles is
# flashed. To go back: delete this file, or take the card out, and restart.
card=/mnt/extsd

# The app asks the recorder in a way that only Ripples 1.2.3 and later answer, so
# it brings its own. Only one can run: the installed one has to quit first. If it
# does not, it stays.
run_recorder()
{
	n=0
	while pidof record > /dev/null; do
		if [ $n -ge 15 ]; then
			echo "develop.sh: the installed recorder does not quit, so it stays"
			return
		fi
		# Seldom: requests that are left over would end the new one.
		[ $((n % 5)) -ne 0 ] || /mnt/app/app/record/gogglecmd -rec quit
		sleep 1
		n=$((n + 1))
	done
	echo "develop.sh: running the recorder from the card"
	"$card/run_record.sh" "$card/record"
}

if [ -e "$card/HDZGOGGLE" ]; then
	if [ -e "$card/record" ] && [ -e "$card/run_record.sh" ]; then
		run_recorder >> "$card/hdhero-console.log" 2>&1 &
	fi
	"$card/HDZGOGGLE" >> "$card/hdhero-console.log" 2>&1 &
else
	/mnt/app/app/HDZGOGGLE &
fi
