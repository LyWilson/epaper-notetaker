#pragma once
#include <stdbool.h>
#include <time.h>
/* "/sdcard/rec/YYYYMMDD_HHMMSS.opus", or "_2", "_3"... if taken. */
void rec_name_make(char out[48], const struct tm *t, bool (*exists)(const char *path));
