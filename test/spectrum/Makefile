include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall
INCLUDES := -I../drivers -I../../src -I../../src/core -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni

.PHONY: all run clean

all: test_spectrum

test_spectrum: test_spectrum.c ../drivers/goggles.c
	$(CC) $(CFLAGS) -DHDZGOGGLE2 $(INCLUDES) $(filter %.c,$^) $(RUST_APP) -o $@

run: test_spectrum
	./test_spectrum

clean:
	rm -f test_spectrum
