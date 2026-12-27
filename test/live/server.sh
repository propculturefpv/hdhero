#!/bin/sh
# In a small ARM container: the server, and a feeder in the recorder's place.
#   server.sh h264|h265 STORY    until stopped
#   server.sh stop               ask the server to quit, and say how it went
if [ "$1" = stop ]; then
	if [ ! -s /tmp/code ] && kill -0 "$(tr -d '\0' < /tmp/live.pid)"; then
		echo "server alive"
		/t/feed quit
	fi
	n=0
	while [ ! -s /tmp/code ] && [ $n -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
	echo "exit code $(cat /tmp/code), client wanted: $(/t/feed wanted)"
	exit
fi
mkdir -p /lib /app/confs
cp /t/lib/ld-musl-armhf.so.1 /lib/
cp /t/rtspLive /app/
cp /t/record.conf /app/confs/
[ "$1" = h264 ] || sed -i 's/^h265=.*/h265=1/' /app/confs/record.conf
[ "$2" != multicast ] || sed -i 's/^multicast=.*/multicast=1/' /app/confs/record.conf
/t/feed "/t/$1.clip" $2 &
sleep 0.3
[ "$2" != killed ] || (sleep 4; kill -TERM "$(tr -d '\0' < /tmp/live.pid)") &
LD_LIBRARY_PATH=/t/lib /app/rtspLive
echo $? > /tmp/code
# run.sh still wants to ask how it went, and then stops the container.
sleep 600
