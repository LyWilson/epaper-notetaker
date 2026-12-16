/* C port of Waveshare's epaper_driver_bsp.cpp (V2 example) for this board. */
#include "epd.h"
#include <string.h>
#include "board.h"
#include "driver/gpio.h"
#include "driver/spi_master.h"
#include "epd_luts.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

static spi_device_handle_t s_spi;
static bool s_inited, s_partial_ready;

static void cs(int v) { gpio_set_level(PIN_EPD_CS, v); }
static void dc(int v) { gpio_set_level(PIN_EPD_DC, v); }

static void spi_tx(const uint8_t *d, size_t n)
{
    spi_transaction_t t = { .length = 8 * n, .tx_buffer = d };
    spi_device_polling_transmit(s_spi, &t);
}

static void cmd(uint8_t c) { dc(0); cs(0); spi_tx(&c, 1); cs(1); }
static void dat(uint8_t d) { dc(1); cs(0); spi_tx(&d, 1); cs(1); }
static void dat_buf(const uint8_t *d, size_t n) { dc(1); cs(0); spi_tx(d, n); cs(1); }

bool epd_busy(void) { return gpio_get_level(PIN_EPD_BUSY) == 1; }
static void wait_busy(void) { while (epd_busy()) vTaskDelay(pdMS_TO_TICKS(5)); }

static void hw_reset(void)
{
    gpio_set_level(PIN_EPD_RST, 1); vTaskDelay(pdMS_TO_TICKS(50));
    gpio_set_level(PIN_EPD_RST, 0); vTaskDelay(pdMS_TO_TICKS(20));
    gpio_set_level(PIN_EPD_RST, 1); vTaskDelay(pdMS_TO_TICKS(50));
    wait_busy();
}

static void set_windows(uint16_t xs, uint16_t ys, uint16_t xe, uint16_t ye)
{
    cmd(0x44); dat((xs >> 3) & 0xFF); dat((xe >> 3) & 0xFF);
    cmd(0x45); dat(ys & 0xFF); dat((ys >> 8) & 0xFF); dat(ye & 0xFF); dat((ye >> 8) & 0xFF);
}

static void set_cursor(uint16_t x, uint16_t y)
{
    cmd(0x4E); dat(x & 0xFF);
    cmd(0x4F); dat(y & 0xFF); dat((y >> 8) & 0xFF);
}

static void set_lut(const uint8_t *lut)
{
    cmd(0x32); dat_buf(lut, 153); wait_busy();
    cmd(0x3F); dat(lut[153]);
    cmd(0x03); dat(lut[154]);
    cmd(0x04); dat(lut[155]); dat(lut[156]); dat(lut[157]);
    cmd(0x2C); dat(lut[158]);
}

static void init_full(void)
{
    hw_reset();
    cmd(0x12); wait_busy();                       /* SWRESET */
    cmd(0x01); dat(0xC7); dat(0x00); dat(0x01);   /* driver output control */
    cmd(0x11); dat(0x01);                         /* data entry mode */
    set_windows(0, EPD_W - 1, EPD_H - 1, 0);
    cmd(0x3C); dat(0x01);                         /* border waveform */
    cmd(0x18); dat(0x80);
    cmd(0x22); dat(0xB1); cmd(0x20);              /* load temperature + waveform */
    set_cursor(0, EPD_H - 1);
    wait_busy();
    set_lut(WF_Full_1IN54);
}

static void init_partial(void)
{
    hw_reset();
    set_lut(WF_PARTIAL_1IN54_0);
    cmd(0x37);
    static const uint8_t opt[10] = { 0, 0, 0, 0, 0, 0x40, 0, 0, 0, 0 };
    dat_buf(opt, sizeof(opt));
    cmd(0x3C); dat(0x80);
    cmd(0x22); dat(0xC0); cmd(0x20); wait_busy();
}

void epd_init(void)
{
    if (s_inited) return;
    gpio_config_t out = { .pin_bit_mask = (1ULL << PIN_EPD_RST) | (1ULL << PIN_EPD_DC) | (1ULL << PIN_EPD_CS) | (1ULL << PIN_EPD_PWR),
                          .mode = GPIO_MODE_OUTPUT, .pull_up_en = GPIO_PULLUP_ENABLE };
    gpio_config(&out);
    gpio_config_t in = { .pin_bit_mask = 1ULL << PIN_EPD_BUSY, .mode = GPIO_MODE_INPUT, .pull_up_en = GPIO_PULLUP_ENABLE };
    gpio_config(&in);
    gpio_set_level(PIN_EPD_PWR, 0);               /* active low: panel on */
    cs(1);
    vTaskDelay(pdMS_TO_TICKS(10));
    spi_bus_config_t bus = { .mosi_io_num = PIN_EPD_MOSI, .miso_io_num = -1, .sclk_io_num = PIN_EPD_SCK,
                             .quadwp_io_num = -1, .quadhd_io_num = -1, .max_transfer_sz = EPD_FB_BYTES };
    spi_bus_initialize(SPI2_HOST, &bus, SPI_DMA_CH_AUTO);
    spi_device_interface_config_t dev = { .clock_speed_hz = 20 * 1000 * 1000, .mode = 0, .spics_io_num = -1, .queue_size = 4 };
    spi_bus_add_device(SPI2_HOST, &dev, &s_spi);
    s_inited = true;
}

void epd_draw(const uint8_t fb[EPD_FB_BYTES], bool partial)
{
    epd_init();
    if (!partial || !s_partial_ready) {
        init_full();
        cmd(0x24); dat_buf(fb, EPD_FB_BYTES);     /* new image */
        cmd(0x26); dat_buf(fb, EPD_FB_BYTES);     /* base image for later partial updates */
        cmd(0x22); dat(0xC7); cmd(0x20); wait_busy();
        init_partial();
        s_partial_ready = true;
    } else {
        cmd(0x24); dat_buf(fb, EPD_FB_BYTES);
        cmd(0x22); dat(0xCF); cmd(0x20); wait_busy();
    }
}

void epd_sleep(void)
{
    if (!s_inited) return;
    cmd(0x10); dat(0x01);                         /* deep sleep mode 1 */
    s_partial_ready = false;
}
