#pragma once
#include <stdbool.h>
#include <time.h>
#include "esp_err.h"
/* PCF85063 real-time clock. Time is local time as set by the laptop. */
esp_err_t ext_rtc_init(void);
esp_err_t ext_rtc_get(struct tm *t);
esp_err_t ext_rtc_set(const struct tm *t);
bool ext_rtc_valid(void);   /* false if oscillator-stop flag set or year < 2025 */
