#pragma once
#include <stdint.h>
#define BAT_EMPTY_MV 3300      /* lower wears the battery out, and holds only 13 more minutes */
/* Percent of the recording time left until BAT_EMPTY_MV. */
uint8_t bat_curve_pct(int32_t mv);
