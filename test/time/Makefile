include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Werror

.PHONY: run clean
run: test_time
	./test_time

test_time: test_time.c
	$(CC) $(CFLAGS) -I../../src $^ $(RUST_APP) -o $@

clean:
	rm -f test_time
