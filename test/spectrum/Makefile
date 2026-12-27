include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall
INCLUDES := -I../drivers -I../../src -I../../src/core -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni

.PHONY: all run clean

all: test_spectrum

# The real channel frequencies, without the rest of the scan code.
channels.inc: ../../src/core/scan_core.c
	sed -n '/^const uint16_t scan_analog_idx_to_mhz/,/^};/p' $< | sed '1d;$$d' > $@

test_spectrum: test_spectrum.c ../../src/core/spectrum.c ../drivers/goggles.c channels.inc
	$(CC) $(CFLAGS) -DHDZGOGGLE2 $(INCLUDES) $(filter %.c,$^) $(RUST_APP) -o $@

run: test_spectrum
	./test_spectrum

clean:
	rm -f test_spectrum channels.inc
