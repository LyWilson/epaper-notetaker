#pragma once
#include <stdint.h>
/* Battery hold on, codec powered, speaker amp off, e-paper panel off. */
void power_init(void);
/* Battery charge estimate 0..100 from GPIO4 ADC (V_bat = 2 x V_adc), 10-sample average. */
uint8_t power_battery_pct(void);
uint32_t power_battery_mv(void);
