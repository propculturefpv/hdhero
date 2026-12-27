include ../rust/app.mk
CC ?= cc
CFLAGS = -std=gnu11 -O1 -g -Wall -Wno-unused-parameter -Wno-unused-variable -Wno-unused-function -ffunction-sections -fdata-sections
CPPFLAGS = -D_FILE_OFFSET_BITS=64 -I../../src -I../../src/core -I../../src/driver -I../../lib/lvgl -I../../lib/log/include -I../../lib/minIni/src -I../../lib/esp-loader/include
PRODUCTS = HDZGOGGLE HDZBOXPRO HDZGOGGLE2

.PHONY: run clean
run: $(PRODUCTS)

# Compared with what the C drivers did. See drive.c.
.PHONY: $(PRODUCTS)
$(PRODUCTS):
	$(CC) $(CPPFLAGS) $(CFLAGS) -D$@=1 drive.c goggles.c $(call RUST_APP_FOR,$@) -o drive_$@
	for first in 0 1; do ./drive_$@ $$first || exit 1; done > got_$@.txt
	diff expected/$@.txt got_$@.txt
	$(CC) $(CPPFLAGS) $(CFLAGS) -D$@=1 system.c goggles.c $(call RUST_APP_FOR,$@) -o system_$@
	mkdir -p root_$@ && cd root_$@ && ../system_$@ > ../got_system-$@.txt
	diff expected/system-$@.txt got_system-$@.txt
	$(CC) $(CPPFLAGS) $(CFLAGS) -D$@=1 selftest.c goggles.c $(call RUST_APP_FOR,$@) -o selftest_$@
	./selftest_$@ > got_selftest-$@.txt
	diff expected/selftest-$@.txt got_selftest-$@.txt
	$(CC) $(CPPFLAGS) $(CFLAGS) -D$@=1 video.c goggles.c $(call RUST_APP_FOR,$@) -o video_$@
	for part in 0 1 2 3 4 5 6; do \
		mkdir -p root_$@/$$part && \
		(cd root_$@/$$part && ../../video_$@ $$part > ../../got_video-$@.$$part) & \
	done; wait
	for part in 0 1 2 3 4 5 6; do echo "#### $$part"; cat got_video-$@.$$part; done > got_video-$@.txt
	gzip -dc expected/video-$@.txt.gz > got_expected-$@.txt
	cmp got_expected-$@.txt got_video-$@.txt
	@echo "$@: the drivers do what the C ones did"

clean:
	rm -rf drive_* system_* selftest_* video_* got_* root_*
