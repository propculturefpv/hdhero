#!/usr/bin/env bash
# Runs in the build container. Collects what run.sh needs in
# build_goggle2/live-test.
set -euo pipefail
cd /src
out=build_goggle2/live-test
sysroot=toolchain/arm-buildroot-linux-musleabihf/sysroot
mkdir -p $out/lib
toolchain/bin/arm-linux-gcc -static -O1 -Wall -Werror test/live/feed.c -o $out/feed
for library in $(toolchain/bin/arm-linux-readelf -d "$1" | sed -n 's/.*library: \[\(.*\)\]/\1/p'); do
    case $library in
    libc.so) cp -L $sysroot/lib/libc.so $out/lib/ld-musl-armhf.so.1 ;;
    libgcc_s* | libstdc*) cp -L "$(find -L $sysroot -name "$library" | head -1)" $out/lib/ ;;
    *) echo "unexpected library: $library"; exit 1 ;;
    esac
done
[ -s $out/h264.clip ] && [ -s $out/h265.clip ] || python3 test/live/make_clips.py $out
cp mkapp/app/app/record/confs/record.conf $out/
cp "$1" $out/rtspLive
