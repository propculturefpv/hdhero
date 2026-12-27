#!/usr/bin/env bash
# Run the live stream server on emulated ARM and watch its stream. Each story
# has its own server; all run at once.
#
#   run.sh [--accept] [STORY-CODEC...]      such as tcp-h264
#
# --accept takes the new results as the expected ones. Look at the diff.
# KIT, OUT and RUNS (repeats) can be set from outside.
set -uo pipefail
cd "$(dirname "$0")/../.."
accept=0
[ "${1:-}" != --accept ] || { accept=1; shift; }
kit=${KIT:-$PWD/build_goggle2/live-test}
out=${OUT:-$PWD/tmp/live}
[ -x "$kit/rtspLive" ] && [ -s "$kit/h264.clip" ] || { echo "build the test kit first: build.sh live"; exit 1; }
mkdir -p "$out"
[ $# -gt 0 ] || set -- answers-h264 answers-h265 tcp-h264 tcp-h265 udp-h264 udp-h265 two-h264 two-h265 again-h264 restart-h264 killed-h264 slow-h264 multicast-h264 multicast-h265 ffmpeg-h264 ffmpeg-h265

one() {
    local story=${1%-*} codec=${1#*-} image=hdzero-test server
    [ "$story" != ffmpeg ] || image=hdzero-dev
    server=$(docker run -d --rm --platform linux/arm/v7 -v "$kit:/t:ro" -v "$PWD/test/live:/s:ro" busybox:1.36-musl sh /s/server.sh "$codec" "$story") || return 1
    docker run --rm --network "container:$server" -v "$kit:/t:ro" -v "$PWD/test/live:/s:ro" "$image" \
        python3 /s/client.py "$story" "$codec" "/t/$codec.clip" ${VERBOSE:+-v} 2>&1 | grep -v '^WARNING: The requested image'
    docker exec "$server" sh /s/server.sh stop
    docker logs "$server" > "$out/$1.log" 2>&1
    docker stop -t 1 "$server" > /dev/null
}

pids=()
for name in "$@"; do
    one "$name" > "$out/$name.txt" 2>&1 &
    pids+=($!)
done
failed=0
for name in "$@"; do
    wait "${pids[0]}"
    pids=("${pids[@]:1}")
    [ $accept = 0 ] || cp "$out/$name.txt" "test/live/expected/$name.txt"
    if diff -u "test/live/expected/$name.txt" "$out/$name.txt"; then
        echo "$name: PASS"
    else
        echo "$name: FAIL"
        failed=1
    fi
done
exit $failed
