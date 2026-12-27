#!/usr/bin/env bash
# Runs in the build container. Builds build_goggle2/player-test from player.c and
# the Rust part of the app. That is not optimized here: otherwise it calls its own
# functions directly, and not those of the test.
set -euo pipefail
cd /src
target=armv7-unknown-linux-musleabihf
export CARGO_TARGET_DIR=/src/build_goggle2/rust
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER=/src/toolchain/bin/arm-linux-gcc
(cd rust && cargo rustc --locked --target $target --package app --features goggle2 --crate-type staticlib)
includes=$(grep -o -- '-Ilib[^ '"'"']*' rust/aw-sys/bindings.sh)
wrap=()
for name in pthread_create pthread_join usleep nanosleep clock_nanosleep clock_gettime; do
    wrap+=("-Wl,--wrap=$name")
done
# Our log.h goes before the one of the vendor.
toolchain/bin/arm-linux-gcc -static -Os -w -mfpu=neon -mfloat-abi=hard -ffunction-sections -fdata-sections \
    -DHDZGOGGLE2=1 -DAWCHIP=AW_V5 -D_FILE_OFFSET_BITS=64 -Ilib/log/include $includes \
    -Isrc -Isrc/core -Isrc/driver -Isrc/player -Ilib/lvgl -Ilib/lvgl/lvgl -Ilib/minIni/src \
    test/player/player.c "$CARGO_TARGET_DIR/$target/debug/libhdhero_app.a" "${wrap[@]}" -Wl,-z,muldefs -Wl,--gc-sections -lpthread -lm -o build_goggle2/player-test
