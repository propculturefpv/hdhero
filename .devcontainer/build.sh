#!/usr/bin/env bash
# One reproducible entry point for every HDZero emulator build target.
# EVERY target is compiled INSIDE a devcontainer image; each RUNS natively on its OS.
#
#   build.sh prepare-mac  stage Apple's SDK from your Xcode into .devcontainer (one-time)
#   build.sh images       build all three images (hdzero-dev, hdzero-dev-win, hdzero-dev-mac)
#   build.sh linux        Linux emulator   -> build_emu_linux/HDZGOGGLE     (image: hdzero-dev)
#   build.sh linux-g2     Goggle 2 build   -> build_emu_linux_g2/HDZGOGGLE  (image: hdzero-dev)
#   build.sh windows      Windows emulator -> build_win_x64/HDZGOGGLE.exe   (image: hdzero-dev-win, mingw)
#   build.sh mac          macOS emulator   -> build_xmac/HDZGOGGLE          (image: hdzero-dev-mac, LLVM cross)
#   build.sh firmware-g2  Goggle 2 firmware -> build_goggle2/out/           (image: hdzero-dev)
#   build.sh test         host tests                                       (image: hdzero-test)
#   build.sh pages        open every G2 menu page -> emu-out/pages/        (image: hdzero-dev)
#   build.sh scenes       screenshots of on-screen messages -> emu-out/scenes/
#   build.sh recorder     run the built recorder on emulated ARM against fake media libraries
#   build.sh live         run the built live stream server on emulated ARM and watch its stream
#   build.sh web          run the built web page with the recordings on emulated ARM and use it
#   build.sh player       run the clip player on emulated ARM against fake media libraries
#   build.sh package      check the built firmware package                 (image: hdzero-test)
#   build.sh check        firmware-g2, linux-g2 and test at once, then package, pages, recorder, live, web and player
#   build.sh all          images + linux + windows + mac
#
# Nothing is compiled on the host. The ONLY host-side step is prepare-mac, which
# TARs Apple's (non-redistributable) SDK out of your local Xcode so the mac image
# can COPY it in — SDK staging, not app compilation.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DC="$REPO_ROOT/.devcontainer"
# In a git worktree, .git only names a directory elsewhere. The build asks git for
# the commit, so the container needs that directory too, at the same place.
GIT_DIR_MOUNT=()
if [ -f "$REPO_ROOT/.git" ]; then
    git_dir="$(cd "$REPO_ROOT" && cd "$(git rev-parse --git-common-dir)" && pwd)"
    GIT_DIR_MOUNT=(-v "$git_dir:$git_dir:ro")
fi
DRUN() { docker run --rm -v "$REPO_ROOT:/src" ${GIT_DIR_MOUNT[@]+"${GIT_DIR_MOUNT[@]}"} -w /src "$@"; }
# Keeps downloaded Rust packages between runs.
CARGO=(-v hdhero-cargo:/cargo -e CARGO_HOME=/cargo/home)

# Make sure the target image is present AND current before running it. This goes
# through docker's layer cache, so it's near-instant when nothing changed, but it
# rebuilds when the Dockerfile or its base image changes. That matters: a plain
# "build only if missing" check would leave a *stale* image in place after e.g. the
# glibc-floor base pin changes, silently building a binary against the wrong glibc.
# (It also avoids the confusing "pull access denied" that a bare `docker run` gives
# when the image was never built locally, since we build rather than pull.)
ensure_image() {
    local img="$1" dockerfile="$2"
    echo ">> ensuring image '$img' is current (${dockerfile})"
    docker build -f "$DC/$dockerfile" -t "$img" "$DC"
}

prepare_mac() {
    local sdk="/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    [ -d "$sdk" ] || sdk="$(xcrun --show-sdk-path 2>/dev/null || true)"
    [ -n "$sdk" ] && [ -d "$sdk" ] || { echo "!! no macOS SDK found — install Xcode / run 'xcode-select --install'"; exit 1; }
    echo ">> staging macOS SDK: $sdk"
    tar -cf "$DC/MacOSX.sdk.tar" -C "$(dirname "$sdk")" "$(basename "$sdk")"
    echo ">> wrote $DC/MacOSX.sdk.tar (gitignored)"
}

images() {
    docker build -f "$DC/Dockerfile"         -t hdzero-dev     "$DC"
    docker build -f "$DC/Dockerfile.windows" -t hdzero-dev-win "$DC"
    [ -f "$DC/MacOSX.sdk.tar" ] || prepare_mac
    docker build -f "$DC/Dockerfile.macos"   -t hdzero-dev-mac "$DC"
}

linux() {
    ensure_image hdzero-dev Dockerfile > /dev/null 2>&1
    DRUN "${CARGO[@]}" hdzero-dev bash -c '
        cmake -S . -B build_emu_linux -DEMULATOR_BUILD=ON -DHDZ_GOGGLE=ON -DCMAKE_BUILD_TYPE=Debug &&
        make -C build_emu_linux -j"$(nproc)"'
}

# Goggle 2 flavour of the Linux emulator. G1 and G2 share the FHD panel but not
# every UI metric (rust/app/src/ui/look.rs) or page feature, so G2-only layout work needs its
# own build. Separate build dir; the G1 build above is untouched.
linux_g2() {
    ensure_image hdzero-dev Dockerfile > /dev/null 2>&1
    DRUN "${CARGO[@]}" hdzero-dev bash -c '
        cmake -S . -B build_emu_linux_g2 -DEMULATOR_BUILD=ON -DHDZ_GOGGLE2=ON -DCMAKE_BUILD_TYPE=Debug &&
        make -C build_emu_linux_g2 -j"$(nproc)"'
}

windows() {
    ensure_image hdzero-dev     Dockerfile          # base for the mingw image
    ensure_image hdzero-dev-win Dockerfile.windows
    DRUN hdzero-dev-win bash -lc '
        cmake -S . -B build_win_x64 -DEMULATOR_BUILD=ON -DHDZ_GOGGLE=ON -DCMAKE_BUILD_TYPE=Debug \
            -DCMAKE_TOOLCHAIN_FILE=.devcontainer/windows-x64.cmake &&
        make -C build_win_x64 -j"$(nproc)"'
}

mac() {
    [ -f "$DC/MacOSX.sdk.tar" ] || prepare_mac
    ensure_image hdzero-dev-mac Dockerfile.macos
    DRUN "${CARGO[@]}" hdzero-dev-mac bash -c '
        cmake -S . -B build_xmac -DEMULATOR_BUILD=ON -DHDZ_GOGGLE=ON -DCMAKE_BUILD_TYPE=Debug \
            -DCMAKE_TOOLCHAIN_FILE=.devcontainer/darwin-arm64.cmake &&
        make -C build_xmac -j"$(nproc)"'
    echo ">> built build_xmac/HDZGOGGLE (arm64 Mach-O) — run natively with: BUILD_DIR=build_xmac ./run-native.sh"
}

TOOLCHAIN=armv7-eabihf--musl--stable-2018.02-2
TOOLCHAIN_SHA256=fcf96bf164c103285cb2cbe4fa25f708e8adb2cf39b576717c4d42955a744060

# The toolchain has files whose names differ only in case, so it cannot be
# unpacked on a normal macOS disk. Keep it in a Docker volume instead.
toolchain() {
    ensure_image hdzero-dev Dockerfile > /dev/null 2>&1
    docker run --rm -v hdhero-toolchain:/toolchain hdzero-dev bash -c '
        set -e
        [ ! -e /toolchain/.ready ] || exit 0
        wget -qO /tmp/t.tar.bz2 "https://toolchains.bootlin.com/downloads/releases/toolchains/armv7-eabihf/tarballs/$0.tar.bz2"
        echo "$1  /tmp/t.tar.bz2" | sha256sum -c
        tar xjf /tmp/t.tar.bz2 --strip-components=1 -C /toolchain
        touch /toolchain/.ready' "$TOOLCHAIN" "$TOOLCHAIN_SHA256"
}

# The source is always at /src, because its path ends up in the binaries.
firmware_g2() {
    toolchain
    DRUN "${CARGO[@]}" -v hdhero-toolchain:/src/toolchain:ro hdzero-dev bash -c '
        git config --global --add safe.directory /src &&
        cmake -S . -B build_goggle2 -DHDZ_GOGGLE2=ON -DCMAKE_BUILD_TYPE=Release \
            -DCMAKE_TOOLCHAIN_FILE=toolchain/share/buildroot/toolchainfile.cmake &&
        make -C build_goggle2 -j"$(nproc)"'
}

run_tests() {
    ensure_image hdzero-test Dockerfile.test > /dev/null 2>&1
    # test/ui keeps its files in memory.
    DRUN --shm-size=512m "${CARGO[@]}" -e CARGO_TARGET_DIR=/cargo/target hdzero-test ./test/run.sh
}

# Needs the firmware build.
recorder() {
    toolchain
    DRUN -v hdhero-toolchain:/src/toolchain:ro hdzero-dev bash -c '
        python3 test/rust/check_layout.py && bash test/recorder/build.sh build_goggle2/record' &&
    "$REPO_ROOT/test/recorder/run.sh"
}

# Needs the firmware build.
live() {
    toolchain
    DRUN -v hdhero-toolchain:/src/toolchain:ro hdzero-dev bash test/live/build.sh build_goggle2/rtspLive &&
    "$REPO_ROOT/test/live/run.sh"
}

# Needs the firmware build.
web() {
    toolchain
    DRUN -v hdhero-toolchain:/src/toolchain:ro hdzero-dev bash test/web/build.sh build_goggle2/rtspLive &&
    "$REPO_ROOT/test/web/run.sh"
}

# Needs the firmware build.
player() {
    toolchain
    DRUN "${CARGO[@]}" -v hdhero-toolchain:/src/toolchain:ro hdzero-dev bash test/player/build.sh &&
    "$REPO_ROOT/test/player/run.sh"
}

pages() {
    ensure_image hdzero-dev Dockerfile > /dev/null 2>&1
    DRUN hdzero-dev python3 test/emulator/walk_pages.py build_emu_linux_g2/HDZGOGGLE emu-out/pages
}

# The app, the recorder and the package for the Box Pro. Not part of check.
firmware_boxpro() {
    toolchain
    DRUN "${CARGO[@]}" -v hdhero-toolchain:/src/toolchain:ro hdzero-dev bash -c '
        git config --global --add safe.directory /src &&
        cmake -S . -B build_boxpro -DHDZ_BOXPRO=ON -DCMAKE_BUILD_TYPE=Release \
            -DCMAKE_TOOLCHAIN_FILE=toolchain/share/buildroot/toolchainfile.cmake &&
        make -C build_boxpro -j"$(nproc)"'
}

check_package() {
    DRUN hdzero-test python3 test/package/check_package.py
}

scenes() {
    ensure_image hdzero-dev Dockerfile > /dev/null 2>&1
    DRUN hdzero-dev python3 test/emulator/scenes.py build_emu_linux_g2/HDZGOGGLE emu-out/scenes
}

# Run the independent steps side by side, one log each, and report them all.
# Everything a person needs to try a build. Run check first.
dist() {
    local out="$REPO_ROOT/${DIST_DIR:-dist}" bin
    bin=("$REPO_ROOT"/build_goggle2/out/HDZERO_GOGGLE2-*.bin)
    [ "${#bin[@]}" = 1 ] && [ -f "${bin[0]}" ] || { echo "need exactly one G2 package in build_goggle2/out"; return 1; }
    [ ! -e "$out" ] || { echo "$out exists, move it away first"; return 1; }
    mkdir -p "$out/emulator/linux-x86_64" &&
    cp "${bin[0]}" "$out/" &&
    card_files build_goggle2 HDZGOGGLE2 "$out/sd-test" &&
    cp "$REPO_ROOT/build_emu_linux_g2/HDZGOGGLE" "$out/emulator/linux-x86_64/" &&
    if [ -x "$REPO_ROOT/build_emu_mac/HDZGOGGLE" ]; then
        # Optional: cmake -S . -B build_emu_mac -DEMULATOR_BUILD=ON -DHDZ_GOGGLE2=ON -DHDZ_GOGGLE=OFF
        mkdir -p "$out/emulator/macos-arm64" && cp "$REPO_ROOT/build_emu_mac/HDZGOGGLE" "$out/emulator/macos-arm64/"
    fi &&
    checksums "$out"
}

checksums() {
    (cd "$1" && find . -type f ! -name SHA256SUMS | LC_ALL=C sort | xargs shasum -a 256 > SHA256SUMS && cat SHA256SUMS)
}

# card_files <build folder> <platform> <out>: what goes on an SD card for a test.
card_files() {
    local built="$REPO_ROOT/$1/out" card="$3"
    mkdir -p "$card" &&
    cp "$REPO_ROOT"/misc/sd-test/* "$built/HDZGOGGLE" "$card/" &&
    echo "$2" > "$card/for-goggles" &&
    # That of an older firmware does not answer our app.
    cp "$built/record" "$built/rtspLive" "$REPO_ROOT/mkapp/app/script/run_record.sh" "$card/" &&
    # The installed firmware does not have our logo. The app looks on the card first.
    local pictures=resource/OSD/GOGGLE &&
    mkdir -p "$card/$pictures/FHD" &&
    cp "$REPO_ROOT/mkapp/app/$pictures/startup.png" "$card/$pictures/" &&
    cp "$REPO_ROOT/mkapp/app/$pictures/FHD/startup.png" "$card/$pictures/FHD/" &&
    # Its parts, with which it moves. Not in the firmware yet.
    cp "$REPO_ROOT"/utilities/splash/parts/*.png "$card/$pictures/" &&
    cp "$REPO_ROOT"/utilities/splash/parts/FHD/*.png "$card/$pictures/FHD/"
}

# Only the files for the card: no Box Pro has run this, so no package to flash.
dist_boxpro() {
    local out="$REPO_ROOT/${DIST_DIR:-dist-boxpro}"
    [ -f "$REPO_ROOT/build_boxpro/out/HDZGOGGLE" ] || { echo "run firmware-boxpro first"; return 1; }
    [ ! -e "$out" ] || { echo "$out exists, move it away first"; return 1; }
    card_files build_boxpro HDZBOXPRO "$out/sd-test" &&
    cp "$REPO_ROOT/misc/sd-test-boxpro/README.txt" "$out/sd-test/" &&
    checksums "$out"
}

check() {
    local logs="$REPO_ROOT/tmp/logs" failed=0 step pids=()
    local steps=(firmware_g2 linux_g2 run_tests)
    mkdir -p "$logs"
    toolchain > "$logs/toolchain.log" 2>&1
    for step in "${steps[@]}"; do
        "$step" > "$logs/$step.log" 2>&1 &
        pids+=($!)
    done
    for i in "${!steps[@]}"; do
        if wait "${pids[$i]}"; then
            echo "${steps[$i]}: PASS"
        else
            echo "${steps[$i]}: FAIL, see tmp/logs/${steps[$i]}.log"
            tail -n 30 "$logs/${steps[$i]}.log"
            failed=1
        fi
    done
    [ "$failed" = 0 ] || return 1
    local size
    size=$(wc -c < "$REPO_ROOT/build_goggle2/mkapp/ota_app/app.fex")
    echo "app partition: $size of 8388608 bytes, $((8388608 - size)) free"
    if check_package > "$logs/package.log" 2>&1; then
        echo "package: PASS"
    else
        echo "package: FAIL"
        cat "$logs/package.log"
        failed=1
    fi
    recorder > "$logs/recorder.log" 2>&1 &
    pids=($!)
    live > "$logs/live.log" 2>&1 &
    pids+=($!)
    web > "$logs/web.log" 2>&1 &
    pids+=($!)
    player > "$logs/player.log" 2>&1 &
    pids+=($!)
    if [ "${SKIP_PAGES:-0}" = 0 ]; then
        pages > "$logs/pages.log" 2>&1 || failed=1
        grep -vE ': PASS$|WARNING' "$logs/pages.log"
    fi
    for name in recorder live web player; do
        if wait "${pids[0]}"; then
            echo "$name: PASS"
        else
            echo "$name: FAIL"
            grep -E ': FAIL|^[-+]|rror' "$logs/$name.log" | tail -n 40
            failed=1
        fi
        pids=("${pids[@]:1}")
    done
    return $failed
}

case "${1:-all}" in
    prepare-mac) prepare_mac ;;
    images)      images ;;
    linux)       linux ;;
    linux-g2)    linux_g2 ;;
    firmware-g2) firmware_g2 ;;
    firmware-boxpro) firmware_boxpro ;;
    test)        run_tests ;;
    pages)       pages ;;
    scenes)      scenes ;;
    recorder)    recorder ;;
    live)        live ;;
    web)         web ;;
    player)      player ;;
    package)     check_package ;;
    check)       check ;;
    dist)        dist ;;
    dist-boxpro) dist_boxpro ;;
    windows)     windows ;;
    mac)         mac ;;
    all)         images; linux; windows; mac ;;
    *) echo "usage: build.sh {prepare-mac|images|linux|linux-g2|firmware-g2|firmware-boxpro|test|pages|scenes|recorder|live|web|package|check|dist|dist-boxpro|windows|mac|all}"; exit 2 ;;
esac
