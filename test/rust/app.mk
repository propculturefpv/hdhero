# What a C test needs to link the Rust part of the app. The first use builds it.
RUST_APP_SH := $(dir $(realpath $(lastword $(MAKEFILE_LIST))))app.sh
RUST_APP_FOR = $(shell $(RUST_APP_SH) $(1))
RUST_APP = $(call RUST_APP_FOR,HDZGOGGLE2)
