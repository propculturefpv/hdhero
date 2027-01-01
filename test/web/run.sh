#!/usr/bin/env bash
# Run the web page with the recordings on emulated ARM, and use it as a browser does.
set -uo pipefail
cd "$(dirname "$0")/../.."
kit=$PWD/build_goggle2/web-test
[ -x "$kit/rtspLive" ] && [ -s "$kit/h264.mp4" ] || { echo "build the test kit first: build.sh web"; exit 1; }
server=$(docker run -d --rm --init --platform linux/arm/v7 -v "$kit:/t:ro" -v "$PWD/test/web:/s:ro" busybox:1.36-musl sh /s/server.sh) || exit 1
trap 'docker stop -t 1 "$server" > /dev/null' EXIT
docker run --rm --network "container:$server" --pid "container:$server" --cap-add SYS_PTRACE -v "$PWD/test/web:/s:ro" hdzero-dev python3 /s/client.py
result=$?
address=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$server")
docker run --rm -v "$PWD/test/web:/s:ro" hdzero-dev python3 /s/client.py "$address" || result=1
log=$(docker logs "$server" 2>&1)
echo "$log"
for line in "listens when it comes back" "a second one ends too" "already running"; do
    grep -qF "$line" <<< "$log" || { echo "missing: $line"; result=1; }
done
[ $result = 0 ] && echo "web: PASS"
exit $result
