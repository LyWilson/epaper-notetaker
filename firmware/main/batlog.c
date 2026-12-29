#include "batlog.h"
#include <stdio.h>
#include <sys/stat.h>
#include "bat_line.h"
#include "driver/usb_serial_jtag.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "power.h"
#include "recorder.h"
#include "rtc.h"
#include "storage.h"

#define LOG_FILE STORAGE_MOUNT "/battery.csv"
#define EVERY_US (60 * 1000000LL)

static SemaphoreHandle_t s_lock;
static bool s_on;
static int64_t s_next;

static bool add_line(void)
{
    /* Opened and closed each time: the battery will run out without warning. */
    FILE *f = fopen(LOG_FILE, "a");
    if (!f) return false;
    const char *state = usb_serial_jtag_is_connected() ? "usb" : recorder_running() ? "rec" : "idle";
    struct tm t;
    bool clock = ext_rtc_get(&t) == ESP_OK;
    char line[64];
    bat_line_make(line, sizeof(line), clock ? &t : NULL, (uint32_t)(esp_timer_get_time() / 1000000), state, power_battery_mv());
    struct stat st;
    bool ok = (stat(LOG_FILE, &st) == 0 && st.st_size > 0) || fputs(BAT_LINE_HEADER, f) >= 0;
    ok = ok && fputs(line, f) >= 0;
    return fclose(f) == 0 && ok;
}

void batlog_start(void)
{
    struct stat st;
    s_lock = xSemaphoreCreateMutex();
    s_on = stat(LOG_FILE, &st) == 0;
}

void batlog_tick(void)
{
    if (!s_lock || esp_timer_get_time() < s_next) return;
    s_next = esp_timer_get_time() + EVERY_US;
    xSemaphoreTake(s_lock, portMAX_DELAY);
    if (s_on) add_line();
    xSemaphoreGive(s_lock);
}

bool batlog_on(void)
{
    if (!s_lock || storage_mount() != ESP_OK) return false;
    xSemaphoreTake(s_lock, portMAX_DELAY);
    s_on = add_line();
    bool on = s_on;
    xSemaphoreGive(s_lock);
    return on;
}

bool batlog_off(char *kept, size_t cap)
{
    if (!s_lock) return false;
    xSemaphoreTake(s_lock, portMAX_DELAY);
    struct stat st;
    int n = 1;
    do snprintf(kept, cap, STORAGE_MOUNT "/battery_%d.csv", n++);
    while (stat(kept, &st) == 0);
    bool ok = rename(LOG_FILE, kept) == 0;
    if (ok) s_on = false;
    xSemaphoreGive(s_lock);
    return ok;
}
