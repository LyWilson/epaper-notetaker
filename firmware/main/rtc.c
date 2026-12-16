#include "rtc.h"
#include "board.h"
#include "i2c_bus.h"

static i2c_master_dev_handle_t s_dev;

static uint8_t bcd2bin(uint8_t v) { return (v >> 4) * 10 + (v & 0x0F); }
static uint8_t bin2bcd(int v) { return (uint8_t)(((v / 10) << 4) | (v % 10)); }

esp_err_t ext_rtc_init(void)
{
    if (s_dev) return ESP_OK;
    i2c_master_bus_handle_t bus = i2c_bus_get();
    if (!bus) return ESP_FAIL;
    i2c_device_config_t cfg = { .dev_addr_length = I2C_ADDR_BIT_LEN_7, .device_address = RTC_I2C_ADDR, .scl_speed_hz = 100000 };
    return i2c_master_bus_add_device(bus, &cfg, &s_dev);
}

esp_err_t ext_rtc_get(struct tm *t)
{
    if (ext_rtc_init() != ESP_OK) return ESP_FAIL;
    uint8_t reg = 0x04, r[7];
    esp_err_t e = i2c_master_transmit_receive(s_dev, &reg, 1, r, 7, 100);
    if (e != ESP_OK) return e;
    *t = (struct tm){
        .tm_sec = bcd2bin(r[0] & 0x7F), .tm_min = bcd2bin(r[1] & 0x7F), .tm_hour = bcd2bin(r[2] & 0x3F),
        .tm_mday = bcd2bin(r[3] & 0x3F), .tm_wday = r[4] & 0x07, .tm_mon = bcd2bin(r[5] & 0x1F) - 1,
        .tm_year = bcd2bin(r[6]) + 100, .tm_isdst = -1,
    };
    return (r[0] & 0x80) ? ESP_ERR_INVALID_STATE : ESP_OK;   /* OS flag: clock was stopped */
}

esp_err_t ext_rtc_set(const struct tm *t)
{
    if (ext_rtc_init() != ESP_OK) return ESP_FAIL;
    uint8_t w[8] = { 0x04, bin2bcd(t->tm_sec), bin2bcd(t->tm_min), bin2bcd(t->tm_hour), bin2bcd(t->tm_mday),
                     (uint8_t)t->tm_wday, bin2bcd(t->tm_mon + 1), bin2bcd(t->tm_year % 100) };
    return i2c_master_transmit(s_dev, w, sizeof(w), 100);   /* writing seconds clears OS flag */
}

bool ext_rtc_valid(void)
{
    struct tm t;
    return ext_rtc_get(&t) == ESP_OK && t.tm_year + 1900 >= 2025;
}
