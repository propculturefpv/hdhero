include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra
CFLAGS += -Wno-unused-parameter -Wno-unused-function -Wno-unused-variable -ffunction-sections -fdata-sections
CPPFLAGS += -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/log/include -I../../lib/minIni/src
PRODUCTS = HDZGOGGLE HDZGOGGLE2 HDZBOXPRO
CASES = retry-ui retry-hdmi other-sources transient-loss recovery present-unknown

.PHONY: run clean $(PRODUCTS)

run: $(PRODUCTS)

# In a folder of its own, for the files that it writes.
$(PRODUCTS):
	$(CC) $(CPPFLAGS) $(CFLAGS) -D$@=1 test_hdmi_reacquire.c ../drivers/goggles.c $(call RUST_APP_FOR,$@) -Wl,--gc-sections -o test_hdmi_reacquire_$@
	mkdir -p root_$@
	@set -e; cd root_$@; for scenario in $(CASES); do ../test_hdmi_reacquire_$@ $$scenario; done

clean:
	rm -rf test_hdmi_reacquire_HDZ* root_*
