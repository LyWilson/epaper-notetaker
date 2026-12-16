#pragma once
#include "driver/i2c_master.h"
/* Shared I2C bus (ES8311, PCF85063 RTC, SHTC3). Created on first use. */
i2c_master_bus_handle_t i2c_bus_get(void);
