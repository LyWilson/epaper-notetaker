#include "storage.h"
#include "board.h"
#include "driver/sdmmc_host.h"
#include "esp_vfs_fat.h"
#include "ff.h"
#include "sdmmc_cmd.h"

static sdmmc_card_t *s_card;

esp_err_t storage_mount(void)
{
    if (s_card) return ESP_OK;
    esp_vfs_fat_sdmmc_mount_config_t mcfg = {
        .format_if_mount_failed = false, .max_files = 4, .allocation_unit_size = 32 * 1024,
    };
    sdmmc_host_t host = SDMMC_HOST_DEFAULT();
    host.max_freq_khz = SDMMC_FREQ_HIGHSPEED;
    sdmmc_slot_config_t slot = SDMMC_SLOT_CONFIG_DEFAULT();
    slot.width = 1;
    slot.clk = PIN_SD_CLK;
    slot.cmd = PIN_SD_CMD;
    slot.d0 = PIN_SD_D0;
    slot.flags |= SDMMC_SLOT_FLAG_INTERNAL_PULLUP;
    esp_err_t err = esp_vfs_fat_sdmmc_mount(STORAGE_MOUNT, &host, &slot, &mcfg, &s_card);
    if (err != ESP_OK) s_card = NULL;
    return err;
}

bool storage_present(void)
{
    return s_card && sdmmc_get_status(s_card) == ESP_OK;
}

static void fs_space(uint64_t *total, uint64_t *freeb)
{
    FATFS *fs; DWORD fre;
    *total = *freeb = 0;
    if (f_getfree("0:", &fre, &fs) != FR_OK) return;
    uint64_t csz = (uint64_t)fs->csize * fs->ssize;
    *total = (uint64_t)(fs->n_fatent - 2) * csz;
    *freeb = (uint64_t)fre * csz;
}

uint64_t storage_free_bytes(void)  { uint64_t t, f; fs_space(&t, &f); return f; }
uint64_t storage_total_bytes(void) { uint64_t t, f; fs_space(&t, &f); return t; }

esp_err_t storage_format(void)
{
    if (!s_card) return ESP_ERR_INVALID_STATE;
    return esp_vfs_fat_sdcard_format(STORAGE_MOUNT, s_card);
}
