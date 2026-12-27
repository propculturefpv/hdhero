#!/usr/bin/env bash
# Regenerate src/ffi.rs from the headers under src/ and LVGL. Needed after a
# change to a header that Rust uses. Then run test/rust/check_layout.py.
#
# The three products share all types, so one file is enough. Types of the C
# library come from the libc crate, as they differ between systems.
set -euo pipefail
cd "$(dirname "$0")/../.."
"$PWD/rust/aw-sys/bindings.sh" --image-only
docker run --rm -v "$PWD:/src" -v hdhero-toolchain:/toolchain:ro -w /src hdzero-bindgen bash -c '
sys=/toolchain/arm-buildroot-linux-musleabihf/sysroot
bindgen rust/app/wrapper.h -o rust/app/src/ffi.rs \
    --use-core --default-enum-style consts --no-prepend-enum-name --no-doc-comments --with-derive-default \
    --allowlist-file "(.*/)?((src/(core|driver|ui|lang|player|record|bmi270)|lib/log/include|lib/minIni/src)/.*|src/util/sdcard.h)" \
    --allowlist-function "lv_.*" --allowlist-type "lv_.*" --allowlist-var "(lv|LV)_.*" \
    --blocklist-type "pthread_.*|__pthread|FILE|_IO_FILE|tm|timeval|timespec|time_t|suseconds_t|va_list|__builtin_va_list|__va_list" \
    --blocklist-function "log_printf|.*_va|lv_.*vsnprintf|lv_vsnprintf" \
    --raw-line "use libc::{pthread_mutex_t, pthread_t, time_t, timeval, tm, FILE};" \
    --raw-line "type va_list = ::core::ffi::c_void;" \
    -- --target=armv7-unknown-linux-musleabihf --sysroot=$sys -mfloat-abi=hard -D_GNU_SOURCE -DAWCHIP=AW_V5 -D_FILE_OFFSET_BITS=64 \
    -DHDZGOGGLE2=1 -I. -Isrc -Isrc/core -Isrc/driver -Isrc/player -Ilib/lvgl -Ilib/log/include -Ilib/minIni/src -Ilib/esp-loader/include -Ilib/linux/include'
# The recorded sizes are those on the goggles.
python3 - <<'P'
import re
path = "rust/app/src/ffi.rs"
text = open(path).read()
text = re.sub(r"(#\[allow\(clippy::unnecessary_operation, clippy::identity_op\)\]\nconst _: \(\) = )", r'#[cfg(target_arch = "arm")]\n\1', text)
open(path, "w").write(text)
P
(cd rust && cargo fmt --package app)
