include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -O1 -g -Wall -Wextra -Wno-unused-parameter -Wno-unused-variable -Wno-unused-function
CFLAGS += -ffunction-sections -fdata-sections
CPPFLAGS += -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/log/include -I../../lib/minIni/src
SOURCES = test_camera_mode.c ../drivers/goggles.c ../../src/core/msp_displayport.c ../../src/core/app_state.c
PRODUCTS = HDZBOXPRO HDZGOGGLE HDZGOGGLE2

.PHONY: run clean $(PRODUCTS)
run: $(PRODUCTS)

# In a folder of its own, for the files that it writes.
$(PRODUCTS):
	$(CC) $(CPPFLAGS) $(CFLAGS) -D$@=1 $(SOURCES) $(call RUST_APP_FOR,$@) -Wl,--gc-sections -Wl,--wrap=Display_Osd -o test_camera_$@
	mkdir -p root_$@ && cd root_$@ && ../test_camera_$@

clean:
	rm -rf test_camera_HDZ* root_*
