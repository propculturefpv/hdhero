#!/usr/bin/env bash
# Run the player on emulated ARM with fake media libraries, and compare its calls
# with those of the C player. Needs build.sh first.
set -uo pipefail
cd "$(dirname "$0")/../.."
mkdir -p tmp
docker run --rm --init --platform linux/arm/v7 -v "$PWD/build_goggle2/player-test:/player:ro" busybox:1.36-musl /player > tmp/player.txt
result=$?
gzip -dc test/player/expected.txt.gz | diff - tmp/player.txt | head -n 40
if [ $result = 0 ] && gzip -dc test/player/expected.txt.gz | cmp -s - tmp/player.txt; then
    echo "player: PASS"
else
    echo "player: FAIL"
    exit 1
fi
