#pragma once
#include <stddef.h>
#include <stdint.h>
#include "esp_err.h"
#include "freertos/FreeRTOS.h"

/* ES8311 mic via I2S. Captures stereo 16-bit frames; the mic channel is chosen by AUDIO_MIC_SLOT. */
esp_err_t audio_in_init(int sample_rate_hz, int mic_gain_db);
/* Reads `samples` mono samples (mic channel only). Returns samples read, <0 on error. */
int audio_in_read(int16_t *buf, size_t samples, TickType_t timeout);
/* Reads raw interleaved stereo frames (for the mic test). Returns frames read. */
int audio_in_read_stereo(int16_t *buf, size_t frames);
esp_err_t audio_in_set_gain(int mic_gain_db);
void audio_in_deinit(void);

#ifndef AUDIO_MIC_SLOT
#define AUDIO_MIC_SLOT 0   /* 0 = left, 1 = right; confirmed by mic test */
#endif
