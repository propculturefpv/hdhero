include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Wno-unused-function -Wno-old-style-declaration -g
INCLUDES := -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni/src -I../../lib/esp-loader/include
PRODUCTS := HDZGOGGLE HDZBOXPRO HDZGOGGLE2

.PHONY: run clean $(PRODUCTS)
run: $(PRODUCTS)

# The app brings its own main.
$(PRODUCTS):
	$(CC) $(CFLAGS) -ffunction-sections -fdata-sections -D$@=1 $(INCLUDES) boot.c ../drivers/goggles.c $(call RUST_APP_FOR,$@) -o boot_$@
	./boot_$@ > got_$@.txt
	gzip -dc expected/boot-$@.txt.gz | diff - got_$@.txt
	@echo "$@: starts as the C version did"

clean:
	rm -f boot_HDZ* got_*
