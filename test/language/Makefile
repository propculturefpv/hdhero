include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -g -fsanitize=address,undefined -fno-sanitize-recover=all
INCLUDES := -I../../src -I../.. -I../../lib/minIni/src

.PHONY: run clean
run: test_language
	./test_language

test_language: test_language.c ../../lib/minIni/src/minIni.c
	$(CC) $(CFLAGS) -DHDZGOGGLE2=1 $(INCLUDES) $^ -Wl,--wrap=ini_browse $(RUST_APP) -o $@

clean:
	rm -f test_language
