#!/bin/sh
# The goggles run this at startup when it is in the root of the SD card.
# It starts the app from the card. Nothing on the goggles is flashed.
# To go back: delete this file, or take the card out, and restart.
card=/mnt/extsd
if [ -e "$card/HDZGOGGLE" ]; then
	"$card/HDZGOGGLE" >> "$card/hdhero-console.log" 2>&1 &
else
	/mnt/app/app/HDZGOGGLE &
fi
