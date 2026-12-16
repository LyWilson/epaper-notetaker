#include "power.h"
#include "board.h"
#include "driver/gpio.h"

void power_init(void)
{
    gpio_config_t io = {
        .pin_bit_mask = (1ULL << PIN_PWR_HOLD) | (1ULL << PIN_AUDIO_PWR) | (1ULL << PIN_PA_EN) | (1ULL << PIN_EPD_PWR),
        .mode = GPIO_MODE_OUTPUT,
    };
    gpio_config(&io);
    gpio_set_level(PIN_PWR_HOLD, 1);   /* stay powered on battery */
    gpio_set_level(PIN_AUDIO_PWR, 0);  /* active low: codec on */
    gpio_set_level(PIN_PA_EN, 0);      /* speaker amp off */
    gpio_set_level(PIN_EPD_PWR, 1);    /* active low: panel off until display task */
}

#include "esp_adc/adc_cali.h"
#include "esp_adc/adc_cali_scheme.h"
#include "esp_adc/adc_oneshot.h"

static adc_oneshot_unit_handle_t s_adc;
static adc_cali_handle_t s_cali;

uint32_t power_battery_mv(void)
{
    if (!s_adc) {
        adc_oneshot_unit_init_cfg_t u = { .unit_id = ADC_UNIT_1 };
        if (adc_oneshot_new_unit(&u, &s_adc) != ESP_OK) return 0;
        adc_oneshot_chan_cfg_t c = { .atten = ADC_ATTEN_DB_12, .bitwidth = ADC_BITWIDTH_DEFAULT };
        adc_oneshot_config_channel(s_adc, ADC_CHANNEL_3, &c);
        adc_cali_curve_fitting_config_t cc = { .unit_id = ADC_UNIT_1, .atten = ADC_ATTEN_DB_12, .bitwidth = ADC_BITWIDTH_DEFAULT };
        adc_cali_create_scheme_curve_fitting(&cc, &s_cali);
    }
    int sum = 0, n = 0;
    for (int i = 0; i < 10; i++) {
        int raw, mv;
        if (adc_oneshot_read(s_adc, ADC_CHANNEL_3, &raw) == ESP_OK && adc_cali_raw_to_voltage(s_cali, raw, &mv) == ESP_OK) { sum += mv; n++; }
    }
    return n ? (uint32_t)(2 * sum / n) : 0;
}

/* Resting LiPo curve, top anchored to the voltage this board reads when its charger
 * reports done (4.06 V, charge LED off). Rough until the Task 6 endurance run measures
 * the real discharge curve. */
static const struct { uint16_t mv; uint8_t pct; } k_curve[] = {
    {4060, 100}, {3950, 85}, {3850, 70}, {3780, 55}, {3720, 40},
    {3670, 25}, {3620, 12}, {3500, 3}, {3300, 0},
};

uint8_t power_battery_pct(void)
{
    /* Exponential average: a single reading taken under load (recording, panel refresh)
     * sags by tens of mV and must not make the shown percentage jump down. */
    static int32_t avg = -1;
    int32_t mv = (int32_t)power_battery_mv();
    if (mv == 0) return 0;
    avg = avg < 0 ? mv : avg + (mv - avg) / 4;
    if (avg >= k_curve[0].mv) return 100;
    for (size_t i = 1; i < sizeof(k_curve) / sizeof(k_curve[0]); i++) {
        if (avg >= k_curve[i].mv) {
            int32_t hi = k_curve[i - 1].mv, lo = k_curve[i].mv;
            return (uint8_t)(k_curve[i].pct + (avg - lo) * (k_curve[i - 1].pct - k_curve[i].pct) / (hi - lo));
        }
    }
    return 0;
}
