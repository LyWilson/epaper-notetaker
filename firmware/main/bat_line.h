#pragma once
#include <stddef.h>
#include <stdint.h>
#include <time.h>
#define BAT_LINE_HEADER "time,up_s,state,mv\n"
/* "2026-12-29 14:02:00,3600,rec,3912\n"; t is NULL when the clock was never set. */
void bat_line_make(char *out, size_t cap, const struct tm *t, uint32_t up_s, const char *state, uint32_t mv);
