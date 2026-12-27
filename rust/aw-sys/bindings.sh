#!/usr/bin/env bash
# Regenerate src/bindings.rs from the vendor headers. Only needed when
# wrapper.h or a header changes. Then run test/rust/check_layout.py.
set -euo pipefail
cd "$(dirname "$0")/../.."
docker build -q -t hdzero-bindgen - > /dev/null <<'D'
FROM rust:1.100.1-slim-bookworm
RUN apt-get update && apt-get -y install --no-install-recommends libclang-dev clang && \
    cargo install --locked bindgen-cli --version 0.72.1 && rustup component add rustfmt
D
[ "${1:-}" != --image-only ] || exit 0
docker run --rm -v "$PWD:/src" -v hdhero-toolchain:/toolchain:ro -w /src hdzero-bindgen bash -c '
sys=/toolchain/arm-buildroot-linux-musleabihf/sysroot
bindgen rust/aw-sys/wrapper.h -o rust/aw-sys/src/bindings.rs \
    --use-core --default-enum-style consts --no-prepend-enum-name --no-doc-comments --with-derive-default \
    --allowlist-function "$(paste -sd"|" rust/aw-sys/functions.txt)" \
    --allowlist-var "K_.*|AV_(PKT_FLAG_KEY|INPUT_BUFFER_PADDING_SIZE|NOPTS_VALUE)|AVFMT_NOFILE|AVIO_FLAG_WRITE" \
    --allowlist-type "MPP_EVENT_TYPE|AUDIO_SAMPLE_RATE_E|AUDIO_BIT_WIDTH_E|H26[45]_LEVEL_E|H26[45]E_NALU_TYPE_E" \
    -- --target=armv7-unknown-linux-musleabihf --sysroot=$sys -mfloat-abi=hard -D_GNU_SOURCE -DAWCHIP=AW_V5 -D_FILE_OFFSET_BITS=64 \
    -Ilib/linux/include -Ilib/linux/include/video -Ilib/linux/include/media -Ilib/ffmpeg/include -Ilib/softwinner/include/system/public/include -Ilib/softwinner/include/system/public/include/vo -Ilib/softwinner/include/system/public/include/utils -Ilib/softwinner/include/middleware/sample/configfileparser -Ilib/softwinner/include/middleware/media/LIBRARY/libcedarx/libcore/common/iniparser -Ilib/softwinner/include/middleware/include -Ilib/softwinner/include/middleware/include/utils -Ilib/softwinner/include/middleware/include/media -Ilib/softwinner/include/middleware/media/include/utils -Ilib/softwinner/include/middleware/media/include/component -Ilib/softwinner/include/middleware/media/LIBRARY/libcedarc/include -Ilib/softwinner/include/middleware/media/LIBRARY/libisp/include -Ilib/softwinner/include/middleware/media/LIBRARY/libisp/isp_tuning'
