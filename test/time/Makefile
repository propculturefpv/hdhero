CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Werror

.PHONY: run clean
run: test_time
	./test_time

test_time: test_time.c ../../src/util/time.c
	$(CC) $(CFLAGS) -I../../src $^ -o $@

clean:
	rm -f test_time
