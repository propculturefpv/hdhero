#!/usr/bin/env bash
# Runs in the build container. Collects what scenario.sh needs in
# build_goggle2/recorder-test: the C library, FFmpeg, and fake media libraries.
set -euo pipefail
cd /src
out=build_goggle2/recorder-test
gcc=toolchain/bin/arm-linux-gcc
sysroot=toolchain/arm-buildroot-linux-musleabihf/sysroot
mkdir -p $out/lib
includes=$(grep -o -- '-Ilib[^ '"'"']*' rust/aw-sys/bindings.sh)
$gcc -shared -fPIC -O1 -w -DAWCHIP=AW_V5 -D_FILE_OFFSET_BITS=64 -Irust/aw-sys $includes \
    test/recorder/fake_mpp.c -o $out/lib/libfake.so
$gcc -Os -Ilib/log/include test/recorder/drive.c lib/log/src/record_control.c -o $out/drive
echo > $out/empty.c
# The closed libraries want the real hardware. Empty ones take their place.
for library in $(toolchain/bin/arm-linux-readelf -d "$1" | sed -n 's/.*library: \[\(.*\)\]/\1/p'); do
    case $library in
    libav*.so.*) cp -L lib/ffmpeg/lib/$library $out/lib/ ;;
    libc.so) cp -L $sysroot/lib/libc.so $out/lib/ld-musl-armhf.so.1 ;;
    libgcc_s* | libstdc*) cp -L $(find -L $sysroot -name $library | head -1) $out/lib/ ;;
    *) $gcc -shared -Wl,-soname,$library $out/empty.c -o $out/lib/$library ;;
    esac
done
cp mkapp/app/app/record/confs/record.conf $out/
cp "$1" $out/record
