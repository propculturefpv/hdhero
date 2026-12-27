#!/bin/sh
# app.sh [HDZGOGGLE|HDZBOXPRO|HDZGOGGLE2] [emulator]
# Build the Rust part of the app and print the linker arguments for it.
cd "$(dirname "$0")/../../rust" || exit 1
product=${1:-HDZGOGGLE2}
feature=$(echo "${product#HDZ}" | tr '[:upper:]' '[:lower:]')
# A folder for each product, so that they do not overwrite each other.
feature=$feature${2:+,$2}
CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}/$feature
export CARGO_TARGET_DIR
cargo rustc --quiet --locked --package app --features "$feature" --crate-type staticlib >&2 || exit 1
# A test may bring its own version of a function, and it wins. What the test
# does not use may call C functions that are not there, and is left out.
echo "$CARGO_TARGET_DIR/debug/libhdhero_app.a -Wl,-z,muldefs -Wl,--gc-sections -lpthread -ldl -lm"
