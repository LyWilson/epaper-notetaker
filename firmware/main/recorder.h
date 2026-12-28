#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "esp_err.h"

#define RECORDER_BITRATE_BPS   20000   /* findings.md: owner listening pick */
#define RECORDER_SYNC_SECONDS  5       /* flush + fsync interval (power-loss safety) */

esp_err_t recorder_start(char out_path[48]);   /* needs storage mounted and audio_in initialised */
esp_err_t recorder_stop(void);                 /* returns within 500 ms; file closed and playable */
uint32_t recorder_elapsed_s(void);
bool recorder_running(void);
const char *recorder_path(void);               /* file of the current or last recording */
/* Fired from the recorder task after a write failure, file already closed.
 * err = ESP_ERR_NO_MEM when the card is full, ESP_FAIL otherwise. */
void recorder_set_error_cb(void (*cb)(esp_err_t err));
/* Encode time per 20 ms frame, average over the recording, in microseconds. */
uint32_t recorder_avg_encode_us(void);
/* Test hook: make writes fail after `bytes` bytes (0 = off). */
void recorder_debug_fail_after(size_t bytes);
