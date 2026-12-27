include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -g -ffunction-sections -fdata-sections
INCLUDES := -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni/src -I../../lib/esp-loader/include
PRODUCTS := HDZGOGGLE HDZBOXPRO HDZGOGGLE2

.PHONY: run clean freeze $(PRODUCTS)
run: $(PRODUCTS) freeze

freeze:
	$(CC) $(CFLAGS) -Wno-unused-function -DHDZGOGGLE2=1 $(INCLUDES) freeze.c ../drivers/goggles.c ../../src/core/scan_core.c $(RUST_APP) -o session_freeze
	./session_freeze

$(PRODUCTS):
	$(CC) $(CFLAGS) -D$@=1 $(INCLUDES) session.c ../drivers/goggles.c ../../src/core/scan_core.c $(call RUST_APP_FOR,$@) -o session_$@
	./session_$@ > got_$@.txt
	gzip -dc expected/$@.txt.gz | diff - got_$@.txt
	@echo "$@: talks with the backpack as the C version did"

clean:
	rm -f session_HDZ* session_freeze got_*
