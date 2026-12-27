include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Wno-unused-function -Wno-unused-variable -g -ffunction-sections -fdata-sections
INCLUDES := -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni/src
PRODUCTS := HDZGOGGLE HDZBOXPRO HDZGOGGLE2

.PHONY: run clean test_dvr_naming test_dvr_restart $(PRODUCTS)
run: test_dvr_restart $(PRODUCTS)

# These two use the same message queue.
test_dvr_restart: test_dvr_naming
test_dvr_naming test_dvr_restart:
	$(CC) $(CFLAGS) -DHDZGOGGLE2=1 $(INCLUDES) $@.c ../drivers/goggles.c $(RUST_APP) -o run_$@
	./run_$@

$(PRODUCTS):
	$(CC) $(CFLAGS) -D$@=1 $(INCLUDES) control.c ../drivers/goggles.c $(call RUST_APP_FOR,$@) -o run_$@
	./run_$@ > got_$@.txt
	gzip -dc expected/control-$@.txt.gz | diff - got_$@.txt
	@echo "$@: as in C"

clean:
	rm -f run_* got_*
