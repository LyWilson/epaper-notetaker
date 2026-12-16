#pragma once
#include "freertos/FreeRTOS.h"
#include "freertos/queue.h"
/* BOOT (GPIO0) debounced press -> posts app_event_t EV_PRESS to q. */
void button_init(QueueHandle_t q);
