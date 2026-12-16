#pragma once
#include <stdint.h>

typedef struct { uint16_t cp; uint8_t w; uint32_t off; } glyph_t;
typedef struct { uint8_t h; uint16_t count; const glyph_t *glyphs; const uint8_t *bitmap; } font_t;

extern const font_t font_small;
extern const font_t font_big;
extern const font_t font_timer;
