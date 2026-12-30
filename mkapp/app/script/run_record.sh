#!/bin/sh
# Run the recorder, and start it again if it crashes. The app then connects to
# the new one and carries on recording.
#
# Only a crash (killed by a signal, status 128 and up) is repaired. Status 0 is
# "asked to quit", which the storage scripts do before they unmount the card,
# and 1 is "one is already running".
#
# With another recorder as its argument, as from the SD card, it runs that one.
#
# The braces make the shell read all of this first: an update can replace the
# file while it runs.
{
RECORD=${1:-/mnt/app/app/record/record}
crashes=0
while :; do
	read -r began _ < /proc/uptime
	"$RECORD"
	status=$?
	[ $status -ge 128 ] || exit $status
	read -r now _ < /proc/uptime
	# A recorder that ran for ten minutes has earned a clean slate.
	[ $((${now%.*} - ${began%.*})) -lt 600 ] || crashes=0
	crashes=$((crashes + 1))
	echo "record crashed with status $status ($crashes)"
	[ $crashes -le 5 ] || exit $status
	sleep 1
done
}
