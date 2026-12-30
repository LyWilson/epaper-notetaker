idf_component_register(
    SRCS "main.c" "power.c" "audio_in.c" "storage.c" "devctl.c" "ogg_opus.c" "rec_name.c" "i2c_bus.c" "rtc.c" "recorder.c" "app_sm.c" "epd.c" "ui.c" "fonts.c" "button.c" "ble_link.c" "batlog.c" "bat_line.c" "bat_curve.c"
    INCLUDE_DIRS "."
    REQUIRES driver esp_driver_i2s esp_driver_i2c esp_driver_sdmmc fatfs sdmmc vfs esp_driver_usb_serial_jtag esp_adc esp_timer esp_psram esp_driver_spi esp_driver_gpio esp_app_format bt nvs_flash)
