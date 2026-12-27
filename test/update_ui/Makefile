include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Werror -g -fsanitize=address,undefined

.PHONY: run clean
run: test_update_monitor
	./test_update_monitor
test_update_monitor: test_update_monitor.c ../../lib/log/src/log.c
	$(CC) $(CFLAGS) -I../../src -I../../lib/log/include $^ $(RUST_APP) -o $@
clean:
	rm -f test_update_monitor
