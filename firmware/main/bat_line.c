#include "bat_line.h"
#include <stdio.h>

void bat_line_make(char *out, size_t cap, const struct tm *t, uint32_t up_s, const char *state, uint32_t mv)
{
    char when[32] = "";
    if (t) strftime(when, sizeof(when), "%Y-%m-%d %H:%M:%S", t);
    snprintf(out, cap, "%s,%lu,%s,%lu\n", when, (unsigned long)up_s, state, (unsigned long)mv);
}
