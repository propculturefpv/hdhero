include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -g
INCLUDES := -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/log/include -I../../lib/minIni/src
PRODUCTS := HDZGOGGLE HDZBOXPRO HDZGOGGLE2

.PHONY: run clean $(PRODUCTS)
run: overflow $(PRODUCTS)
	./overflow

overflow: overflow.c
	$(CC) $(CFLAGS) -fsanitize=address,undefined -DHDZGOGGLE2=1 $(INCLUDES) $^ $(RUST_APP) -o $@

$(PRODUCTS):
	$(CC) $(CFLAGS) -D$@=1 $(INCLUDES) packets.c ../drivers/goggles.c $(call RUST_APP_FOR,$@) -o packets_$@
	./packets_$@ | diff expected/$@.txt -
	@echo "$@: reads packets as the C version did"

clean:
	rm -f overflow packets_HDZ*
