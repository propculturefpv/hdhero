include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Wno-unused-function -g -ffunction-sections -fdata-sections
INCLUDES := -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni/src
PRODUCTS := HDZGOGGLE HDZBOXPRO HDZGOGGLE2

.PHONY: run clean $(PRODUCTS)
run: $(PRODUCTS)

$(PRODUCTS):
	$(CC) $(CFLAGS) -D$@=1 $(INCLUDES) input.c ../drivers/goggles.c $(call RUST_APP_FOR,$@) -o run_$@
	./run_$@ > got_$@.txt
	gzip -dc expected/input-$@.txt.gz | diff - got_$@.txt
	@echo "$@: the dial and the buttons do what they did in C"

clean:
	rm -f run_* got_*
