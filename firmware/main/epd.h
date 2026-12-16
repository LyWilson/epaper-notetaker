#pragma once
/* 1.54" 200x200 B/W e-paper (SSD1681-class). Framebuffer: 5000 bytes, bit=1 white, MSB = leftmost. */
#include <stdbool.h>
#include <stdint.h>

#define EPD_W 200
#define EPD_H 200
#define EPD_FB_BYTES (EPD_W * EPD_H / 8)

void epd_init(void);                                  /* panel power + SPI; no refresh */
void epd_draw(const uint8_t fb[EPD_FB_BYTES], bool partial);   /* blocks until refresh done */
bool epd_busy(void);
void epd_sleep(void);                                 /* deep sleep; next draw re-inits (full) */
