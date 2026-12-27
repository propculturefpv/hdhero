include ../rust/app.mk
CC ?= cc
CFLAGS = -std=gnu11 -O1 -g -Wall -Wno-unused-parameter -Wno-unused-variable -Wno-unused-function -ffunction-sections -fdata-sections
CPPFLAGS = -D_FILE_OFFSET_BITS=64 -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/log/include -I../../lib/minIni/src
PRODUCTS = HDZGOGGLE HDZBOXPRO HDZGOGGLE2

.PHONY: run clean
run: $(PRODUCTS)

# Compared with what the C drivers did. See drive.c.
.PHONY: $(PRODUCTS)
$(PRODUCTS):
	$(CC) $(CPPFLAGS) $(CFLAGS) -D$@=1 drive.c goggles.c $(call RUST_APP_FOR,$@) -o drive_$@
	for first in 0 1; do ./drive_$@ $$first || exit 1; done > got_$@.txt
	diff expected/$@.txt got_$@.txt
	@echo "$@: the drivers do what the C ones did"

clean:
	rm -f drive_* got_*
