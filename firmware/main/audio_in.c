#include "audio_in.h"
#include <stdlib.h>
#include <string.h>
#include "board.h"
#include "i2c_bus.h"
#include "driver/i2s_std.h"
#include "esp_codec_dev.h"
#include "esp_codec_dev_defaults.h"
#include "esp_log.h"
#include "esp_check.h"

static const char *TAG = "audio_in";
static i2s_chan_handle_t s_rx, s_tx;
static esp_codec_dev_handle_t s_rec;
static int16_t *s_stereo;          /* scratch for mono extraction */
static size_t s_stereo_frames;

esp_err_t audio_in_init(int sample_rate_hz, int mic_gain_db)
{
    if (s_rec) return audio_in_set_gain(mic_gain_db);   /* already running */
    i2c_master_bus_handle_t bus = i2c_bus_get();
    if (!bus) return ESP_FAIL;

    i2s_chan_config_t chan_cfg = I2S_CHANNEL_DEFAULT_CONFIG(I2S_NUM_0, I2S_ROLE_MASTER);
    chan_cfg.auto_clear = true;
    ESP_RETURN_ON_ERROR(i2s_new_channel(&chan_cfg, &s_tx, &s_rx), TAG, "i2s chan");
    i2s_std_config_t std_cfg = {
        .clk_cfg = I2S_STD_CLK_DEFAULT_CONFIG(sample_rate_hz),
        .slot_cfg = I2S_STD_PHILIPS_SLOT_DEFAULT_CONFIG(I2S_DATA_BIT_WIDTH_16BIT, I2S_SLOT_MODE_STEREO),
        .gpio_cfg = { .mclk = PIN_I2S_MCLK, .bclk = PIN_I2S_BCLK, .ws = PIN_I2S_WS,
                      .dout = PIN_I2S_DOUT, .din = PIN_I2S_DIN },
    };
    std_cfg.clk_cfg.mclk_multiple = I2S_MCLK_MULTIPLE_256;
    ESP_RETURN_ON_ERROR(i2s_channel_init_std_mode(s_tx, &std_cfg), TAG, "i2s tx");
    ESP_RETURN_ON_ERROR(i2s_channel_init_std_mode(s_rx, &std_cfg), TAG, "i2s rx");
    i2s_channel_enable(s_tx);
    i2s_channel_enable(s_rx);

    audio_codec_i2s_cfg_t i2s_cfg = { .port = I2S_NUM_0, .rx_handle = s_rx, .tx_handle = s_tx };
    const audio_codec_data_if_t *data_if = audio_codec_new_i2s_data(&i2s_cfg);
    audio_codec_i2c_cfg_t i2c_cfg = { .port = I2C_NUM_0, .addr = ES8311_CODEC_DEFAULT_ADDR, .bus_handle = bus };
    const audio_codec_ctrl_if_t *ctrl_if = audio_codec_new_i2c_ctrl(&i2c_cfg);
    const audio_codec_gpio_if_t *gpio_if = audio_codec_new_gpio();
    es8311_codec_cfg_t es_cfg = {
        .ctrl_if = ctrl_if, .gpio_if = gpio_if, .codec_mode = ESP_CODEC_DEV_WORK_MODE_ADC,
        .pa_pin = -1, .use_mclk = true, .digital_mic = false,
    };
    const audio_codec_if_t *codec_if = es8311_codec_new(&es_cfg);
    if (!data_if || !ctrl_if || !codec_if) return ESP_FAIL;
    esp_codec_dev_cfg_t dev_cfg = { .dev_type = ESP_CODEC_DEV_TYPE_IN, .codec_if = codec_if, .data_if = data_if };
    s_rec = esp_codec_dev_new(&dev_cfg);
    if (!s_rec) return ESP_FAIL;
    esp_codec_dev_sample_info_t fs = { .sample_rate = sample_rate_hz, .channel = 2, .bits_per_sample = 16 };
    if (esp_codec_dev_open(s_rec, &fs) != ESP_CODEC_DEV_OK) return ESP_FAIL;
    return audio_in_set_gain(mic_gain_db);
}

esp_err_t audio_in_set_gain(int mic_gain_db)
{
    return esp_codec_dev_set_in_gain(s_rec, (float)mic_gain_db) == ESP_CODEC_DEV_OK ? ESP_OK : ESP_FAIL;
}

int audio_in_read_stereo(int16_t *buf, size_t frames)
{
    return esp_codec_dev_read(s_rec, buf, frames * 4) == ESP_CODEC_DEV_OK ? (int)frames : -1;
}

int audio_in_read(int16_t *buf, size_t samples, TickType_t timeout)
{
    (void)timeout; /* esp_codec_dev_read blocks until filled */
    if (samples > s_stereo_frames) {
        free(s_stereo);
        s_stereo = malloc(samples * 4);
        s_stereo_frames = s_stereo ? samples : 0;
        if (!s_stereo) return -1;
    }
    if (audio_in_read_stereo(s_stereo, samples) < 0) return -1;
    for (size_t i = 0; i < samples; i++) buf[i] = s_stereo[2 * i + AUDIO_MIC_SLOT];
    return (int)samples;
}

void audio_in_deinit(void)
{
    if (s_rec) { esp_codec_dev_close(s_rec); esp_codec_dev_delete(s_rec); s_rec = NULL; }
    if (s_rx) { i2s_channel_disable(s_rx); i2s_del_channel(s_rx); s_rx = NULL; }
    if (s_tx) { i2s_channel_disable(s_tx); i2s_del_channel(s_tx); s_tx = NULL; }
}
