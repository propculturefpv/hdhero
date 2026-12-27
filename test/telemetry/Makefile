CC ?= cc
CFLAGS ?= -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Werror -g -fsanitize=address,undefined -fno-sanitize-recover=all
INCLUDES := -I../../src -I../../src/core -I../../lib/lvgl -I../../lib/log/include -I../../lib/minIni/src

.PHONY: run clean
run: test_telemetry_srt
	./test_telemetry_srt

test_telemetry_srt: test_telemetry_srt.c ../../src/core/telemetry_srt.c ../../src/record/rolling.c
	$(CC) $(CFLAGS) -DHDZGOGGLE2=1 $(INCLUDES) $^ -pthread -o $@

clean:
	rm -f test_telemetry_srt
