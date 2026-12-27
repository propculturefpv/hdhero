#!/bin/sh
# Build the Rust part of the app and print the linker arguments for it.
cd "$(dirname "$0")/../../rust" || exit 1
cargo rustc --quiet --locked --package app --crate-type staticlib >&2 || exit 1
# A test may bring its own version of a function, and it wins. What the test
# does not use may call C functions that are not there, and is left out.
echo "${CARGO_TARGET_DIR:-$PWD/target}/debug/libhdhero_app.a -Wl,-z,muldefs -Wl,--gc-sections -lpthread -ldl -lm"
