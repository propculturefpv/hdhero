#!/usr/bin/env bash
# Run the recorder on emulated ARM, with the goggles' C library and FFmpeg and
# with fake media libraries, through each story in scenario.sh. All at once,
# each in its own container.
#
#   run.sh [--accept] [SCENARIO...]
#
# The expected results were first made with the C recorder that this one
# replaced. They are the same but for what it got wrong:
#   - the thumbnail was read after its buffer had been given back
#   - fixed quality (rc=2) never reached the encoder
#   - with sound on, a failing card was not noticed
# --accept takes the new results as the expected ones. Look at the diff.
set -uo pipefail
cd "$(dirname "$0")/../.."
accept=0
[ "${1:-}" != --accept ] || { accept=1; shift; }
kit=$PWD/build_goggle2/recorder-test
out=$PWD/tmp/recorder
[ -x "$kit/record" ] && [ -x "$kit/drive" ] || { echo "build the test kit first: build.sh recorder"; exit 1; }
mkdir -p "$out"
[ $# -gt 0 ] || set -- $(sed -n 's/^\([a-z][a-z0-9-]*\)).*/\1/p' test/recorder/scenario.sh)
pids=()
for name in "$@"; do
    card=()
    [ "$name" != card-fails ] || card=(--tmpfs /mnt/extsd:size=20m)
    docker run --rm --platform linux/arm/v7 ${card[@]+"${card[@]}"} -v "$kit:/t:ro" -v "$PWD/test/recorder:/s:ro" \
        busybox:1.36-musl sh /s/scenario.sh /t/record "$name" > "$out/$name.txt" 2>&1 &
    pids+=($!)
done
failed=0
for name in "$@"; do
    wait "${pids[0]}"
    pids=("${pids[@]:1}")
    [ $accept = 0 ] || cp "$out/$name.txt" "test/recorder/expected/$name.txt"
    if diff -u "test/recorder/expected/$name.txt" "$out/$name.txt"; then
        echo "$name: PASS"
    else
        echo "$name: FAIL"
        failed=1
    fi
done
exit $failed
