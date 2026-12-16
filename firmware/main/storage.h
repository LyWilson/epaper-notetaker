#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "esp_err.h"
#define STORAGE_MOUNT "/sdcard"
esp_err_t storage_mount(void);          /* never formats */
bool storage_present(void);
uint64_t storage_free_bytes(void);
uint64_t storage_total_bytes(void);
esp_err_t storage_format(void);         /* FAT32; only called on explicit owner command */
