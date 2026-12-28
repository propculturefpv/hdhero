#!/bin/sh
# run.sh PROGRAM STORIES: all of them, side by side, and print them in order.
program=$1 stories=$2 cpus=$(nproc)
out=$(mktemp -d) || exit 1
each=$(((stories + cpus * 2 - 1) / (cpus * 2)))
seq 1 "$each" "$stories" | xargs -P "$cpus" -I{} sh -c 'last=$(($1 + '"$each"' - 1)); "$0" "$1" $((last < '"$stories"' ? last : '"$stories"')) > "$2/$(printf %05d "$1")" 2>&1' "$program" {} "$out"
result=$?
cat "$out"/*
rm -r "$out"
exit $result
