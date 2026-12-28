#include "recorder.h"
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include "audio_in.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "impl/esp_opus_enc.h"
#include "ogg_opus.h"
#include "rec_name.h"
#include "rtc.h"
#include "storage.h"

#define FRAME_SAMPLES 320                  /* 20 ms at 16 kHz */
#define FRAMES_PER_SYNC (RECORDER_SYNC_SECONDS * 50)

static const char *TAG = "recorder";
static FILE *s_file;
static ogg_opus_t *s_ogg;
static void *s_enc;
static volatile bool s_run;
static volatile uint32_t s_frames;
static uint64_t s_enc_us_total;
static SemaphoreHandle_t s_done;
static void (*s_err_cb)(esp_err_t);
static char s_path[48];
static size_t s_written, s_fail_after;
static int s_write_errno;

void recorder_set_error_cb(void (*cb)(esp_err_t)) { s_err_cb = cb; }
void recorder_debug_fail_after(size_t bytes) { s_fail_after = bytes; }
uint32_t recorder_elapsed_s(void) { return s_frames / 50; }
bool recorder_running(void) { return s_run; }
const char *recorder_path(void) { return s_path; }
uint32_t recorder_avg_encode_us(void) { return s_frames ? (uint32_t)(s_enc_us_total / s_frames) : 0; }

static int file_write(void *ctx, const uint8_t *d, size_t n)
{
    if (s_fail_after && s_written + n > s_fail_after) { s_write_errno = EIO; return -1; }
    if (fwrite(d, 1, n, (FILE *)ctx) != n) { s_write_errno = errno; return -1; }
    s_written += n;
    return 0;
}

static bool path_exists(const char *p) { struct stat st; return stat(p, &st) == 0; }

static void close_file(void)
{
    if (s_file) { fflush(s_file); fsync(fileno(s_file)); fclose(s_file); s_file = NULL; }
    if (s_enc) { esp_opus_enc_close(s_enc); s_enc = NULL; }
}

static void rec_task(void *arg)
{
    int16_t *pcm = heap_caps_malloc(FRAME_SAMPLES * 2, MALLOC_CAP_INTERNAL);
    uint8_t pkt[1500];
    esp_err_t failure = ESP_OK;
    while (s_run) {
        if (audio_in_read(pcm, FRAME_SAMPLES, portMAX_DELAY) != FRAME_SAMPLES) { failure = ESP_FAIL; break; }
        int64_t t0 = esp_timer_get_time();
        esp_audio_enc_in_frame_t in = { .buffer = (uint8_t *)pcm, .len = FRAME_SAMPLES * 2 };
        esp_audio_enc_out_frame_t out = { .buffer = pkt, .len = sizeof(pkt) };
        if (esp_opus_enc_process(s_enc, &in, &out) != ESP_AUDIO_ERR_OK) { failure = ESP_FAIL; break; }
        s_enc_us_total += (uint64_t)(esp_timer_get_time() - t0);
        if (ogg_opus_packet(s_ogg, pkt, out.encoded_bytes, 960) != 0) { failure = ESP_FAIL; break; }
        s_frames++;
        if (s_frames % FRAMES_PER_SYNC == 0) {
            if (ogg_opus_flush(s_ogg) != 0 || fflush(s_file) != 0) { failure = ESP_FAIL; break; }
            fsync(fileno(s_file));
        }
    }
    if (failure == ESP_OK) {
        ogg_opus_end(s_ogg);
    } else {
        ogg_opus_flush(s_ogg);  /* best effort; earlier pages are already safe */
        ESP_LOGE(TAG, "recording stopped: errno %d", s_write_errno);
    }
    close_file();
    free(pcm);
    bool was_running = s_run;
    s_run = false;
    xSemaphoreGive(s_done);
    if (failure != ESP_OK && was_running && s_err_cb)
        s_err_cb(s_write_errno == ENOSPC ? ESP_ERR_NO_MEM : ESP_FAIL);
    vTaskDelete(NULL);
}

esp_err_t recorder_start(char out_path[48])
{
    if (s_run) return ESP_ERR_INVALID_STATE;
    if (!storage_present()) return ESP_ERR_NOT_FOUND;
    if (!s_done) s_done = xSemaphoreCreateBinary();
    if (!s_ogg) s_ogg = heap_caps_malloc(sizeof(ogg_opus_t), MALLOC_CAP_SPIRAM);
    if (!s_ogg) return ESP_ERR_NO_MEM;

    struct tm t;
    if (ext_rtc_get(&t) != ESP_OK) memset(&t, 0, sizeof(t));   /* unset clock: year 1900, suffixes keep names unique */
    mkdir(STORAGE_MOUNT "/rec", 0777);
    rec_name_make(out_path, &t, path_exists);
    strlcpy(s_path, out_path, sizeof(s_path));

    esp_opus_enc_config_t cfg = ESP_OPUS_ENC_CONFIG_DEFAULT();
    cfg.sample_rate = 16000;
    cfg.channel = 1;
    cfg.bitrate = RECORDER_BITRATE_BPS;
    cfg.frame_duration = ESP_OPUS_ENC_FRAME_DURATION_20_MS;
    cfg.application_mode = ESP_OPUS_ENC_APPLICATION_VOIP;
    cfg.complexity = 3;   /* 5 cost 11 ms per 20 ms frame (55% of a core) */
    cfg.enable_vbr = true;
    if (esp_opus_enc_open(&cfg, sizeof(cfg), &s_enc) != ESP_AUDIO_ERR_OK) return ESP_FAIL;

    s_file = fopen(out_path, "wb");
    if (!s_file) { close_file(); return ESP_FAIL; }
    setvbuf(s_file, NULL, _IOFBF, 16 * 1024);
    s_written = 0;
    s_write_errno = 0;
    s_frames = 0;
    s_enc_us_total = 0;
    ogg_opus_begin(s_ogg, file_write, s_file, (uint32_t)esp_timer_get_time(), 16000);
    if (s_ogg->error) { close_file(); return ESP_FAIL; }

    s_run = true;
    xSemaphoreTake(s_done, 0);
    if (xTaskCreatePinnedToCore(rec_task, "rec", 40 * 1024, NULL, 10, NULL, 1) != pdPASS) {
        s_run = false; close_file(); return ESP_ERR_NO_MEM;
    }
    return ESP_OK;
}

esp_err_t recorder_stop(void)
{
    if (!s_run) return ESP_OK;
    s_run = false;
    return xSemaphoreTake(s_done, pdMS_TO_TICKS(500)) == pdTRUE ? ESP_OK : ESP_ERR_TIMEOUT;
}
