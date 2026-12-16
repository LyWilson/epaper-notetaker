#pragma once
/* Pin map for Waveshare ESP32-S3-ePaper-1.54 V2. Sources: tools/findings.md */
#define BOARD_REV        2

/* Audio: ES8311 over I2S + I2C */
#define PIN_I2S_MCLK     14
#define PIN_I2S_BCLK     15
#define PIN_I2S_WS       38
#define PIN_I2S_DIN      16   /* mic data into ESP32 */
#define PIN_I2S_DOUT     45
#define PIN_AUDIO_PWR    42   /* active LOW = codec powered */
#define PIN_PA_EN        46   /* speaker amp, kept off (low) */
#define ES8311_I2C_ADDR  0x18 /* 7-bit */

/* I2C bus: RTC PCF85063, SHTC3, ES8311 */
#define PIN_I2C_SDA      47
#define PIN_I2C_SCL      48
#define RTC_I2C_ADDR     0x51
#define PIN_RTC_INT      5

/* E-paper 200x200, SPI2 */
#define PIN_EPD_BUSY     8
#define PIN_EPD_RST      9
#define PIN_EPD_DC       10
#define PIN_EPD_CS       11
#define PIN_EPD_SCK      12
#define PIN_EPD_MOSI     13
#define PIN_EPD_PWR      6    /* active LOW = panel powered */

/* microSD: SDMMC 1-bit (no CS pin) */
#define PIN_SD_CLK       39
#define PIN_SD_CMD       41
#define PIN_SD_D0        40

/* Power */
#define PIN_BAT_ADC      4    /* ADC1_CH3, V_bat = V_adc * 2 */
#define PIN_PWR_HOLD     17   /* HIGH = keep battery power on */
#define PIN_PWR_BUTTON   18
#define PIN_BUTTON       0    /* BOOT = record button */
