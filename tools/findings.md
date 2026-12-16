# Hardware findings — Waveshare ESP32-S3-ePaper-1.54

Source repo: ref/waveshare (github.com/waveshareteam/ESP32-S3-ePaper-1.54), examples 02_Example/ESP-IDF/V2.

## Board revision
- esptool flash-id (2026-12-14): ESP32-S3-PICO-1 (LGA56) rev v0.2, embedded flash 8MB, PSRAM 8MB (AP_3v3)
  -> **BOARD_REV 2** (V2). MAC 7c:e8:b1:e0:7c:6c. USB-Serial/JTAG on COM15.

## Pins found (differ from / add to spec §5)
| Function | Value | Source |
|---|---|---|
| SD card | **SDMMC 1-bit**, not SPI: CLK 39, CMD 41, D0 40 (no CS pin) | V2/04_SD_Card/components/sdcard_bsp/sdcard_bsp.c |
| Audio power (ES8311 supply) | GPIO42, **active LOW** = on | V2/07_BATT_PWR_Test/main/user_config.h (Audio_PWR_PIN), board_power_bsp.cpp |
| Speaker PA enable | GPIO46 (codec_board "pa: 46") — keep OFF | V2/08_Audio_Test/components/codec_board/board_cfg.txt |
| EPD panel power | GPIO6, **active LOW** = on | user_config.h EPD_PWR_PIN, board_power_bsp.cpp |
| Battery power hold | GPIO17, **HIGH** = stay on | user_config.h VBAT_PWR_PIN, VBAT_POWER_ON() |
| PWR button (readable) | GPIO18 input | user_config.h PWR_BUTTON_PIN |
| BOOT button | GPIO0, also ext wake pin | user_config.h |
| Battery ADC | GPIO4 = ADC1_CH3, atten 12 dB, **V_bat = V_adc × 2** | V2/01_ADC_Test/components/adc_bsp/adc_bsp.c |
| I2C | SDA 47, SCL 48; RTC PCF85063 @0x51; SHTC3 @0x70 | user_config.h |
| ES8311 | on same I2C, default address (esp_codec_dev ES8311_CODEC_DEFAULT_ADDR, 7-bit 0x18) | codec_board.c default |
| I2S | MCLK 14, BCLK 15, WS 38, DOUT 45, DIN 16; use_mclk 1 | board_cfg.txt |
| EPD | SPI2: DC 10, CS 11, SCK 12, MOSI 13, RST 9, BUSY 8; SSD1681-class (cmds 0x44/0x45/0x4E), full + partial LUTs | V2/08_Audio_Test/components/epaper_driver_bsp/epaper_driver_bsp.cpp |

## Audio notes
- Waveshare example uses esp_codec_dev ~1.3.4, mic gain 15–45 dB in examples, opens record with 2 channels.

## Factory firmware backup
- tools/factory_backup.bin (see below)

## Mic test (2026-12-15, gain 24 dB, recordings/mictest_24.wav)
- Mic is on the **LEFT** I2S slot (right slot silent) -> AUDIO_MIC_SLOT 0.
- Levels: close rms -34 dBFS; ~1 m rms -51.6 dBFS, peak -12.7; noise floor -73 dBFS (SNR ~21 dB at 1 m).
- Clipping: 62 samples, all in second 0 (start transient), none on speech -> **gain 24 dB kept**.
- Whisper large-v3-turbo: everything intelligible at ~1 m; French segment kept in French. 60 s audio -> 31 s wall (incl. model load).
- Opus 16 kbps transcribes identically to WAV. **Default bitrate 20 kbps** (margin for far speakers; ~9 MB/h), pending owner listening.
- GO: mic usable.
