CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Wno-sign-compare -g -fsanitize=address,undefined -fno-sanitize-recover=all
INCLUDES := -I../../src -I../../src/core -I../.. -I../../lib/lvgl -I../../lib/lvgl/lvgl -I../../lib/log/include -I../../lib/minIni/src
SOURCES := test_settings.c ../../src/core/settings.c ../../src/util/random_password.c ../../src/util/filesystem.c ../../lib/minIni/src/minIni.c

.PHONY: run clean
run: test_settings
	./test_settings

test_settings: $(SOURCES)
	$(CC) $(CFLAGS) -DHDZGOGGLE2=1 -DEMULATOR_BUILD=1 $(INCLUDES) $^ -o $@

clean:
	rm -f test_settings
