#pragma once
#include <stdbool.h>
#include <stddef.h>
/* Battery measurement: while /sdcard/battery.csv exists, one line a minute is added to it, also after a
 * restart. Read it with tools/battery.py. */
void batlog_start(void);                               /* after the card is mounted */
void batlog_tick(void);                                /* call every 15 s, adds a line every fourth time; no task of its own, memory is short */
bool batlog_on(void);                                  /* creates the file; false: no card */
bool batlog_off(char *kept, size_t cap);               /* renames it, nothing is deleted; false: was not on */
