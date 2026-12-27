include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter
INCLUDES := -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/log/include -I../../lib/minIni/src

.PHONY: run clean

run: test_sleep
	./test_sleep

test_sleep: test_sleep.c ../drivers/goggles.c
	$(CC) $(CFLAGS) -DHDZGOGGLE2=1 $(INCLUDES) $^ $(RUST_APP) -o $@

clean:
	rm -f test_sleep
