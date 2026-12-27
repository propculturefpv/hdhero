include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Wno-unused-function -g -ffunction-sections -fdata-sections
INCLUDES := -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni/src
TESTS := $(foreach product,HDZGOGGLE HDZBOXPRO HDZGOGGLE2,scan-$(product) switch-$(product) threads-$(product))

.PHONY: run clean $(TESTS)
run: $(TESTS)

$(TESTS): product = $(word 2,$(subst -, ,$@))
$(TESTS):
	$(CC) $(CFLAGS) -D$(product)=1 $(INCLUDES) $(firstword $(subst -, ,$@)).c ../drivers/goggles.c $(call RUST_APP_FOR,$(product)) -o run_$@
	./run_$@ > got_$@.txt
	gzip -dc expected/$@.txt.gz | diff - got_$@.txt
	@echo "$@: as in C"

clean:
	rm -f run_* got_*
