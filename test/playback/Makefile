CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Werror -g -fsanitize=address,undefined -fno-sanitize-recover=all

.PHONY: run clean
run: test_clip_files
	./test_clip_files

test_clip_files: test_clip_files.c ../../src/util/clip_files.c
	$(CC) $(CFLAGS) -I../../src $^ -o $@

clean:
	rm -f test_clip_files
