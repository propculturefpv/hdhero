#!/usr/bin/env bash
# Runs in the build container. Collects what run.sh needs in build_goggle2/web-test.
set -euo pipefail
cd /src
out=build_goggle2/web-test
sysroot=toolchain/arm-buildroot-linux-musleabihf/sysroot
mkdir -p $out/lib
for library in $(toolchain/bin/arm-linux-readelf -d "$1" | sed -n 's/.*library: \[\(.*\)\]/\1/p'); do
    case $library in
    libc.so) cp -L $sysroot/lib/libc.so $out/lib/ld-musl-armhf.so.1 ;;
    libgcc_s*) cp -L "$(find -L $sysroot -name "$library" | head -1)" $out/lib/ ;;
    *) echo "unexpected library: $library"; exit 1 ;;
    esac
done
cp "$1" $out/rtspLive
# As the recorder writes them: H.265 or H.264 without B-frames, and AAC.
clip() {
    [ -s "$out/$1" ] || ffmpeg -v error -y -f lavfi -i "testsrc2=s=1280x720:r=60:d=$2" -f lavfi -i "sine=f=440:r=48000:d=$2" \
        -pix_fmt yuv420p -c:v "$3" -preset ultrafast "${@:4}" -g 60 -b:v 4M -ac 2 -c:a aac -b:a 64k "$out/$1"
}
clip h265.ts 12 libx265 -x265-params log-level=error:scenecut=0:bframes=0:open-gop=0
clip h264.ts 6 libx264 -bf 0
clip h264.mp4 6 libx264 -bf 0
