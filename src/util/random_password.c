#include "random_password.h"

#include <stdio.h>

// 32 characters, so every random byte maps evenly. No i, l, o or 0.
static const char ALPHABET[] = "abcdefghjkmnpqrstuvwxyz123456789";
_Static_assert(sizeof(ALPHABET) == 33, "alphabet must have 32 characters");

bool random_password(char *buffer, size_t size) {
    unsigned char bytes[64];
    if (size < 2 || size - 1 > sizeof(bytes))
        return false;
    FILE *source = fopen("/dev/urandom", "rb");
    if (!source)
        return false;
    const bool ok = fread(bytes, 1, size - 1, source) == size - 1;
    fclose(source);
    if (!ok)
        return false;
    for (size_t i = 0; i < size - 1; i++)
        buffer[i] = ALPHABET[bytes[i] % 32];
    buffer[size - 1] = '\0';
    return true;
}
