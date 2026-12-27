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
// Whether to print the trace. On at first.
extern bool tracing;
// A file that can be read. NULL takes it away.
void set_file(const char *name, const char *text);
// Bytes that arrive at a UART. Returns when they have been read.
void uart_send(int port, const void *data, size_t size);
// Real time, unlike what the drivers sleep.
void pause_ms(int ms);
// Add something to the trace.
void trace(const char *place, const char *format, ...);
