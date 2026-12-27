include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra
INCLUDES := -I../../src

.PHONY: all run clean

all: test_wav_info

test_wav_info: test_wav_info.c
	$(CC) $(CFLAGS) $(INCLUDES) $^ $(RUST_APP) -o $@

run: test_wav_info
	./test_wav_info

clean:
	rm -f test_wav_info
