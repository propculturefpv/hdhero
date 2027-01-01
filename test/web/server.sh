#!/bin/sh
# In a small ARM container: the web page, started as the Wi-Fi scripts do it.
mkdir -p /lib /app /card /tmp
cp /t/lib/ld-musl-armhf.so.1 /lib/
cp /t/rtspLive /app/
cp /t/h265.ts /card/hdz_001.ts
cp /t/h264.ts /card/hdz_002.ts
cp /t/h264.mp4 /card/hdz_003.mp4
echo picture > /card/hdz_001.jpg
echo > /card/hdz_001.ts.star.txt
head -c 100000 /dev/urandom > /card/damaged.ts
LD_LIBRARY_PATH=/t/lib /app/rtspLive web --folder /card --interface eth0 --background
# It comes back only when the port is taken, so that the live stream leaves it alone.
netstat -ltn | grep -q ':80 ' && echo "listens when it comes back"
LD_LIBRARY_PATH=/t/lib /app/rtspLive web --folder /card --interface eth0 --background
echo "a second one ends too"
touch /tmp/ready
sleep 600
