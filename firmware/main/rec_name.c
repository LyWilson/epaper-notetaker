#include "rec_name.h"
#include <stdio.h>

void rec_name_make(char out[48], const struct tm *t, bool (*exists)(const char *path))
{
    /* Bounded fields so the name always fits: "/sdcard/rec/YYYYMMDD_HHMMSS" = 27 chars. */
    char base[32];
    snprintf(base, sizeof(base), "/sdcard/rec/%04u%02u%02u_%02u%02u%02u",
             (unsigned)(t->tm_year + 1900) % 10000u, (unsigned)(t->tm_mon + 1) % 100u,
             (unsigned)t->tm_mday % 100u, (unsigned)t->tm_hour % 100u,
             (unsigned)t->tm_min % 100u, (unsigned)t->tm_sec % 100u);
    snprintf(out, 48, "%.31s.opus", base);
    for (unsigned n = 2; exists(out) && n < 1000; n++) snprintf(out, 48, "%.31s_%u.opus", base, n);
}
