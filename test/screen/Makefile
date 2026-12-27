include ../rust/app.mk
CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -I../../src/core

.PHONY: all run clean

all: test_screen_control

test_screen_control: test_screen_control.c ../drivers/goggles.c
	$(CC) $(CFLAGS) -DHDZGOGGLE2=1 -I../../src -I../../src/driver -pthread $^ $(RUST_APP) -o $@

run: test_screen_control
	./test_screen_control

clean:
	rm -f test_screen_control
