#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Start a new part of the trace.
void story(const char *name);
// What registers read as: numbers that follow from the seed,
void set_noise(uint32_t seed);
// except that one register always has this value.
void set_register(int reg, int value);
// or that this function decides. It answers -1 for a register it does not know.
extern int (*registers)(int port, int device, int reg);
// Called for every register that is written, if set.
extern void (*written)(int port, int device, int reg, int value);
// Called for every command to a DM5680, with the first byte after it, if set.
// The left one is at UART 2, the right one at UART 1.
extern void (*commanded)(int port, int command, int value);
// Called for every GPIO that is set, if set.
extern void (*pin)(int number, bool high);
// Called for every line of the log, if set.
extern void (*logged)(const char *text);
// Whether to print the trace. On at first.
extern bool tracing;
// A file that can be read. NULL takes it away.
void set_file(const char *name, const char *text);
// Files under /etc and /mnt/extsd are kept in a folder of the test. Write one, show one.
void put_file(const char *name, const char *text);
void show_file(const char *name);
// Remove what a run before this one left there.
void clear_files(void);
// Move all clocks, and only the clock on the wall.
void skip_time(long seconds);
void set_wall_clock(long seconds);
// From now on, time passes only with skip_time.
void freeze_time(void);
void skip_us(long us);
// Called for every sleep, in the thread that sleeps, if set.
extern void (*sleeping)(long us);
// The clock chip behind /dev/rtc<index>, or /dev/rtc for 4. Seconds since 1970;
// -1: it fails, -2: there is none, as at first.
void set_rtc(int index, long seconds);
// Something is turned or pressed on /dev/input/event<index>, at this time.
void input_event(int index, long us, int type, int code, int value);
// Returns when that device has been read.
void input_read(int index);
// Bytes that arrive at a UART. Returns when they have been read.
void uart_send(int port, const void *data, size_t size);
// Real time, unlike what the drivers sleep.
void pause_ms(int ms);
// Add something to the trace.
void trace(const char *place, const char *format, ...);
