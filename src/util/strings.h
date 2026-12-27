#pragma once

#include <stdbool.h>
#include <stdio.h>

/* Write one literal POSIX-shell argument, including an empty argument.
 * Do not add quotes around the result or use it as shell syntax. */
int str_write_shell_arg(FILE *stream, const char *text);
