/* Recorder app: BOOT toggles recording, e-paper shows state. devctl console stays available on USB. */
#include <dirent.h>
#include <string.h>
#include "app_sm.h"
#include "audio_in.h"
#include "batlog.h"
#include "ble_link.h"
#include "button.h"
#include "devctl.h"
#include "epd.h"
#include "esp_heap_caps.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/queue.h"
#include "freertos/task.h"
#include "power.h"
#include "recorder.h"
#include "storage.h"
#include "ui.h"
#include "driver/usb_serial_jtag.h"
#include "driver/gpio.h"
#include "driver/rtc_io.h"
#include "esp_sleep.h"
#include "board.h"

#define MIC_GAIN_DB 24                 /* findings.md mic test */
#define FULL_REFRESH_EVERY 20          /* partial refreshes before a ghost-clearing full one (never while recording) */

static QueueHandle_t s_events;
static QueueHandle_t s_draw;           /* latest ui_screen_t to draw (length 1, overwrite) */
static volatile bool s_display_busy;
static volatile bool s_power_off;
static ui_data_t s_ui;
static esp_timer_handle_t s_minute_tmr;

static uint32_t now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }
static void post(app_event_t ev) { xQueueSend(s_events, &ev, 0); }

static uint16_t count_pending(void)
{
    DIR *d = opendir(STORAGE_MOUNT "/rec");
    if (!d) return 0;
    uint16_t n = 0; struct dirent *e;
    while ((e = readdir(d))) { size_t l = strlen(e->d_name); if (l > 5 && strcmp(e->d_name + l - 5, ".opus") == 0) n++; }
    closedir(d);
    return n;
}

/* The last screen ("Éteint" or "Batterie faible") is on the panel (e-paper keeps it unpowered). On battery, releasing the hold
 * pin cuts power. On USB the board stays powered, so deep-sleep until PWR is pressed. */
static void power_down(void)
{
    epd_sleep();
    vTaskDelay(pdMS_TO_TICKS(100));
    gpio_set_level(PIN_PWR_HOLD, 0);
    vTaskDelay(pdMS_TO_TICKS(500));
    rtc_gpio_pullup_en(PIN_PWR_BUTTON);
    esp_sleep_enable_ext0_wakeup(PIN_PWR_BUTTON, 0);
    while (gpio_get_level(PIN_PWR_BUTTON) == 0) vTaskDelay(pdMS_TO_TICKS(20));   /* let go of PWR first */
    esp_deep_sleep_start();
}

static void display_task(void *arg)
{
    uint8_t *fb = heap_caps_malloc(EPD_FB_BYTES, MALLOC_CAP_DMA);
    int partials = FULL_REFRESH_EVERY;   /* first draw is full */
    ui_screen_t scr;
    while (1) {
        xQueueReceive(s_draw, &scr, portMAX_DELAY);
        s_display_busy = true;
        s_ui.rec_s = recorder_elapsed_s();
        ui_render(scr, &s_ui, fb);
        bool full = partials >= FULL_REFRESH_EVERY && scr != SCR_REC;
        epd_draw(fb, !full);
        partials = full ? 0 : partials + 1;
        s_display_busy = false;
        if (s_power_off && (scr == SCR_OFF || scr == SCR_BAT_LOW)) power_down();
        post(EV_REFRESH_DONE);
    }
}

static void battery_tick(void *arg) { post(EV_BATTERY); }
static void minute_tick(void *arg) { post(EV_TICK_MINUTE); }
/* The charger's status pin only drives the LED; the only power signal the chip sees is
 * an active USB link (computer). A wall charger is not detected. */
static void power_poll(void *arg)
{
    bool usb = usb_serial_jtag_is_connected();
    if (usb != s_ui.usb) { s_ui.usb = usb; post(EV_POWER_CHANGED); }
}

static void on_rec_error(esp_err_t e) { post(e == ESP_ERR_NO_MEM ? EV_SD_FULL : EV_SD_ERROR); }
static void on_sent(void) { post(EV_FILES_SENT); }
static void devctl_task(void *arg) { devctl_run(); }

void app_main(void)
{
    power_init();
    s_events = xQueueCreate(16, sizeof(app_event_t));
    s_draw = xQueueCreate(1, sizeof(ui_screen_t));
    epd_init();
    xTaskCreatePinnedToCore(display_task, "display", 6144, NULL, 5, NULL, 0);
    ui_screen_t boot = SCR_BOOTING;
    xQueueOverwrite(s_draw, &boot);

    s_ui.bat_pct = power_battery_pct();
    storage_mount();
    audio_in_init(16000, MIC_GAIN_DB);
    batlog_start();
    recorder_set_error_cb(on_rec_error);
    devctl_set_sent_cb(on_sent);
    button_init(s_events);
    xTaskCreatePinnedToCore(devctl_task, "devctl", 8192, NULL, 3, NULL, 0);
    ble_link_start();
    const esp_timer_create_args_t targs = { .callback = minute_tick, .name = "minute" };
    esp_timer_create(&targs, &s_minute_tmr);
    s_ui.usb = usb_serial_jtag_is_connected();
    const esp_timer_create_args_t pargs = { .callback = power_poll, .name = "power" };
    esp_timer_handle_t ptmr;
    esp_timer_create(&pargs, &ptmr);
    esp_timer_start_periodic(ptmr, 5ULL * 1000 * 1000);   /* started at each recording start so ticks land on whole minutes */

    const esp_timer_create_args_t bargs = { .callback = battery_tick, .name = "battery" };
    esp_timer_handle_t btmr;
    esp_timer_create(&bargs, &btmr);
    esp_timer_start_periodic(btmr, 15ULL * 1000 * 1000);

    app_sm_t sm;
    app_sm_init(&sm);
    sm.shown_pct = s_ui.bat_pct;
    s_ui.pending = count_pending();
    ui_screen_t idle = SCR_IDLE;
    xQueueOverwrite(s_draw, &idle);

    while (1) {
        app_event_t ev;
        xQueueReceive(s_events, &ev, portMAX_DELAY);
        if (ev == EV_BATTERY) { s_ui.bat_pct = power_battery_pct(); batlog_tick(); }
        if (ev == EV_FILES_SENT) s_ui.pending = count_pending();
        app_inputs_t in = { .sd_present = ev != EV_BATTERY && storage_mount() == ESP_OK && storage_present(),
                            .display_busy = s_display_busy, .bat_pct = s_ui.bat_pct, .pending = s_ui.pending,
                            .bat_mv = ev == EV_BATTERY ? power_battery_mv() : 0, .usb = s_ui.usb };
        app_actions_t a = app_sm_step(&sm, ev, now_ms(), &in);
        if (a.start_rec) {
            char path[48];
            if (recorder_start(path) != ESP_OK) post(EV_SD_ERROR);
            else { esp_timer_stop(s_minute_tmr); esp_timer_start_periodic(s_minute_tmr, 60ULL * 1000 * 1000); }
        }
        if (a.stop_rec) {
            recorder_stop();
            esp_timer_stop(s_minute_tmr);
            s_ui.pending = count_pending();
        }
        if (a.power_off) s_power_off = true;
        if (a.redraw) xQueueOverwrite(s_draw, &a.screen);
    }
}
