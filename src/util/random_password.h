#pragma once

#include <stdbool.h>
#include <stddef.h>

// Fill buffer with a random password of size - 1 characters that is easy to read
// off a screen and type on a phone. False, with buffer untouched, if the system
// has no random source.
bool random_password(char *buffer, size_t size);
