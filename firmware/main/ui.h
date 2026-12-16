#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "app_sm.h"
#include "epd.h"

typedef struct { uint8_t bat_pct; uint16_t pending; uint32_t rec_s; bool usb; } ui_data_t;
/* Renders a whole screen into fb (1 = white). Layouts follow the spec §7.2 mockups. */
void ui_render(ui_screen_t s, const ui_data_t *d, uint8_t fb[EPD_FB_BYTES]);
