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

static SemaphoreHandle_t s_lock;
static bool s_on;

static bool add_line(const char *state)
{
    /* Opened and closed each time: the battery will run out without warning. */
    FILE *f = fopen(LOG_FILE, "a");
    if (!f) return false;
    if (!state) state = usb_serial_jtag_is_connected() ? "usb" : recorder_running() ? "rec" : "idle";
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
    if (s_on) add_line("on");   /* tells one run from the next */
}

void batlog_tick(void)
{
    static unsigned n;
    if (!s_lock || n++ % 4) return;
    xSemaphoreTake(s_lock, portMAX_DELAY);
    if (s_on) add_line(NULL);
    xSemaphoreGive(s_lock);
}

bool batlog_on(void)
{
    if (!s_lock || storage_mount() != ESP_OK) return false;
    xSemaphoreTake(s_lock, portMAX_DELAY);
    s_on = add_line(NULL);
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
    s_on = false;               /* also when the card was changed */
    xSemaphoreGive(s_lock);
    return ok;
}
