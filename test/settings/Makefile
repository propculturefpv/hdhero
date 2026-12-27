include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Wno-sign-compare -g -fsanitize=address,undefined -fno-sanitize-recover=all
INCLUDES := -I../../src -I../../src/core -I../.. -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni/src
PRODUCTS := HDZGOGGLE HDZBOXPRO HDZGOGGLE2

.PHONY: run clean $(PRODUCTS)
run: test_settings $(PRODUCTS)
	./test_settings

test_settings: test_settings.c ../../lib/minIni/src/minIni.c
	$(CC) $(CFLAGS) -DHDZGOGGLE2=1 -DEMULATOR_BUILD=1 $(INCLUDES) $^ $(call RUST_APP_FOR,HDZGOGGLE2 emulator) -o $@

$(PRODUCTS):
	$(CC) $(CFLAGS) -D$@=1 -DEMULATOR_BUILD=1 $(INCLUDES) every_setting.c ../../lib/minIni/src/minIni.c $(call RUST_APP_FOR,$@ emulator) -o every_setting_$@
	./every_setting_$@ | diff expected/$@.txt -
	@echo "$@: loads and saves settings as the C version did"

clean:
	rm -f test_settings every_setting_HDZ*
