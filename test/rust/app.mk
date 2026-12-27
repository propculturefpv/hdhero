# What a C test needs to link the Rust part of the app. The first call builds it.
RUST_APP = $(shell $(dir $(realpath $(lastword $(filter %rust/app.mk,$(MAKEFILE_LIST)))))app.sh)
