include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Wno-unused-result -g

.PHONY: run clean
run: test_log
	./test_log | diff expected.txt -
	@echo "log: as in C"
test_log: test_log.c ../../lib/log/src/log.c
	$(CC) $(CFLAGS) -I../../lib/log/include $^ $(RUST_APP) -o $@
clean:
	rm -f test_log
