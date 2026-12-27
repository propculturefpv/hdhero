include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Wno-unused-function -g
INCLUDES := -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni/src
PRODUCTS := HDZGOGGLE HDZBOXPRO HDZGOGGLE2

.PHONY: run clean $(PRODUCTS) $(PRODUCTS:%=overlay-%)
run: overflow $(PRODUCTS) $(PRODUCTS:%=overlay-%)
	./overflow

overflow: overflow.c
	$(CC) $(CFLAGS) -fsanitize=address,undefined -DHDZGOGGLE2=1 $(INCLUDES) $^ $(RUST_APP) -o $@

$(PRODUCTS):
	$(CC) $(CFLAGS) -D$@=1 $(INCLUDES) packets.c ../drivers/goggles.c $(call RUST_APP_FOR,$@) -o packets_$@
	./packets_$@ | diff expected/$@.txt -
	@echo "$@: reads packets as the C version did"

$(PRODUCTS:%=overlay-%): overlay-%:
	$(CC) $(CFLAGS) -ffunction-sections -fdata-sections -D$*=1 $(INCLUDES) overlay.c ../../src/core/osd.c ../drivers/goggles.c $(call RUST_APP_FOR,$*) -o overlay_$*
	./overlay_$* > got_$*.txt
	gzip -dc expected/$@.txt.gz | diff - got_$*.txt
	@echo "$*: draws over the video as recorded"

clean:
	rm -f overflow packets_HDZ* overlay_HDZ* got_*
