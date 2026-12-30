#include "devctl.h"
#include "power.h"
#include "batlog.h"
#include <dirent.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include "esp_app_desc.h"
#include "esp_heap_caps.h"
#include "ble_link.h"
#include "audio_in.h"
#include "driver/usb_serial_jtag.h"
#include "esp_log.h"
#include "esp_rom_crc.h"
#include "storage.h"
#include "recorder.h"
#include "rtc.h"
#include <sys/time.h>

/* A USB transfer that ends on a full 64-byte packet is held by the host until a short
 * packet arrives. After flushing, a lone '\n' guarantees a short final packet. */
static void usb_end(void)
{
    usb_serial_jtag_wait_tx_done(pdMS_TO_TICKS(500));
    usb_serial_jtag_write_bytes("\n", 1, portMAX_DELAY);
    usb_serial_jtag_wait_tx_done(pdMS_TO_TICKS(500));
}
static bool usb_write(const void *d, size_t n) { usb_serial_jtag_write_bytes(d, n, portMAX_DELAY); return true; }
static const devctl_io_t s_usb = { .write = usb_write, .end = usb_end };

static void out(const devctl_io_t *io, const char *s)
{
    if (io->write(s, strlen(s)) && io->end) io->end();
}
static void outf(const devctl_io_t *io, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
static void outf(const devctl_io_t *io, const char *fmt, ...)
{
    char b[300]; va_list ap; va_start(ap, fmt); vsnprintf(b, sizeof(b), fmt, ap); va_end(ap); out(io, b);
}

static int read_line(char *buf, int cap)
{
    int n = 0;
    while (1) {
        uint8_t c;
        if (usb_serial_jtag_read_bytes(&c, 1, portMAX_DELAY) != 1) continue;
        if (c == '\r') continue;
        if (c == '\n') { buf[n] = 0; return n; }
        if (n < cap - 1) buf[n++] = (char)c;
    }
}

static void list_dir(const devctl_io_t *io, const char *dir, int depth)
{
    DIR *d = opendir(dir);
    if (!d) { outf(io, "@@ERR cannot open %s\n", dir); return; }
    struct dirent *e;
    char p[300];
    while ((e = readdir(d))) {
        snprintf(p, sizeof(p), "%s/%s", dir, e->d_name);
        struct stat st;
        if (stat(p, &st) != 0) continue;
        if (S_ISDIR(st.st_mode)) {
            outf(io, "@@LS D %s\n", p);
            if (depth > 0) list_dir(io, p, depth - 1);
        } else {
            outf(io, "@@LS F %s %ld\n", p, (long)st.st_size);
        }
    }
    closedir(d);
}

static void put_le32(uint8_t *p, uint32_t v) { p[0] = v; p[1] = v >> 8; p[2] = v >> 16; p[3] = v >> 24; }

static void wav_header(uint8_t h[44], uint32_t data_bytes, int rate, int ch)
{
    memcpy(h, "RIFF", 4); put_le32(h + 4, 36 + data_bytes); memcpy(h + 8, "WAVEfmt ", 8);
    put_le32(h + 16, 16); h[20] = 1; h[21] = 0; h[22] = ch; h[23] = 0;
    put_le32(h + 24, rate); put_le32(h + 28, rate * ch * 2); h[32] = ch * 2; h[33] = 0; h[34] = 16; h[35] = 0;
    memcpy(h + 36, "data", 4); put_le32(h + 40, data_bytes);
}

/* Records stereo 16 kHz WAV so the laptop can see which slot carries the mic. */
static void cmd_rec(const devctl_io_t *io, int seconds, int gain)
{
    static bool inited;
    if (!inited) {
        esp_err_t e = audio_in_init(16000, gain);
        if (e != ESP_OK) { outf(io, "@@ERR audio_in_init %s\n", esp_err_to_name(e)); return; }
        inited = true;
    } else {
        audio_in_set_gain(gain);
    }
    char path[64];
    snprintf(path, sizeof(path), STORAGE_MOUNT "/mictest_%d.wav", gain);
    FILE *f = fopen(path, "wb");
    if (!f) { out(io, "@@ERR cannot create file\n"); return; }
    uint8_t h[44]; wav_header(h, 0, 16000, 2); fwrite(h, 1, 44, f);
    const int frames = 320;                         /* 20 ms */
    int16_t *buf = malloc(frames * 4);
    uint32_t total = 0;
    int chunks = seconds * 50;
    for (int i = 0; i < chunks; i++) {
        if (audio_in_read_stereo(buf, frames) < 0) { out(io, "@@ERR read\n"); break; }
        fwrite(buf, 1, frames * 4, f);
        total += frames * 4;
        if (i % 250 == 0) outf(io, "@@PROGRESS %d/%d s\n", i / 50, seconds);
    }
    free(buf);
    wav_header(h, total, 16000, 2);
    fseek(f, 0, SEEK_SET); fwrite(h, 1, 44, f); fclose(f);
    outf(io, "@@OK %s %lu\n", path, (unsigned long)(total + 44));
}

/* Wireless copies start on their own, so they must never compete with a recording for the card. */
static bool rec_first(const devctl_io_t *io)
{
    if (!io->wireless || !recorder_running()) return false;
    out(io, "@@ERR recording\n");
    return true;
}

/* GET <path> [offset] [len]: streams a byte range; "@@END <crc32 of range>" follows. */
static void cmd_get(const devctl_io_t *io, const char *args)
{
    if (rec_first(io)) return;
    storage_mount();
    char path[128]; long off = 0, len = -1;
    if (sscanf(args, "%127s %ld %ld", path, &off, &len) < 1) { out(io, "@@ERR GET path [off len]\n"); return; }
    FILE *f = fopen(path, "rb");
    if (!f) { outf(io, "@@ERR not found %s\n", path); return; }
    struct stat st; stat(path, &st);
    if (off < 0 || off > st.st_size) off = st.st_size;
    if (len < 0 || off + len > st.st_size) len = st.st_size - off;
    fseek(f, off, SEEK_SET);
    const char *name = strrchr(path, '/'); name = name ? name + 1 : path;
    char hdr[160];
    int hl = snprintf(hdr, sizeof(hdr), "@@FILE %s %ld %ld %ld\n", name, (long)st.st_size, off, len);
    bool ok = io->write(hdr, hl);   /* data follows directly */
    uint8_t *buf = malloc(4096);
    uint32_t crc = 0;
    long left = len;
    while (ok && left > 0) {
        if (io->wireless && recorder_running()) { ok = false; break; }   /* the app notices and asks again later */
        size_t n = fread(buf, 1, left > 4096 ? 4096 : left, f);
        if (n == 0) break;
        crc = esp_rom_crc32_le(crc, buf, n);
        ok = io->write(buf, n);
        left -= n;
    }
    free(buf); fclose(f);
    if (ok) outf(io, "\n@@END %08lx\n", (unsigned long)crc);
}

static bool file_crc(const char *path, uint32_t *crc, long *total)
{
    storage_mount();
    FILE *f = fopen(path, "rb");
    if (!f) return false;
    uint8_t *buf = malloc(4096); size_t n;
    *crc = 0; *total = 0;
    while ((n = fread(buf, 1, 4096, f)) > 0) { *crc = esp_rom_crc32_le(*crc, buf, n); *total += n; }
    bool ok = !ferror(f);
    free(buf); fclose(f);
    return ok;
}

static void (*s_sent_cb)(void);
void devctl_set_sent_cb(void (*cb)(void)) { s_sent_cb = cb; }

/* SENT <path> <crc>: move a recording out of /rec once the computer proved it has the same bytes. */
static void cmd_sent(const devctl_io_t *io, const char *args)
{
    if (rec_first(io)) return;
    static const char dir[] = STORAGE_MOUNT "/rec/";
    char path[64]; unsigned long want; uint32_t crc; long total;
    if (sscanf(args, "%63s %lx", path, &want) != 2 || strncmp(path, dir, sizeof(dir) - 1) != 0 ||
        strchr(path + sizeof(dir) - 1, '/')) { out(io, "@@ERR SENT /sdcard/rec/<file> <crc>\n"); return; }
    if (recorder_running() && strcmp(path, recorder_path()) == 0) { out(io, "@@ERR still recording\n"); return; }
    if (!file_crc(path, &crc, &total)) { outf(io, "@@ERR not found %s\n", path); return; }
    if (crc != want) { outf(io, "@@ERR crc is %08lx\n", (unsigned long)crc); return; }
    /* Names repeat when the clock was never set: keep both files. */
    char dest[96]; struct stat st; int n = 1;
    mkdir(STORAGE_MOUNT "/sent", 0777);
    snprintf(dest, sizeof(dest), STORAGE_MOUNT "/sent/%s", path + sizeof(dir) - 1);
    while (stat(dest, &st) == 0)
        snprintf(dest, sizeof(dest), STORAGE_MOUNT "/sent/%d_%s", ++n, path + sizeof(dir) - 1);
    if (rename(path, dest) != 0) { outf(io, "@@ERR cannot move %s\n", path); return; }
    if (s_sent_cb) s_sent_cb();
    outf(io, "@@OK sent %s\n", dest);
}

/* CRC <path>: whole-file CRC32 (zlib-compatible). */
static void cmd_crc(const devctl_io_t *io, const char *path)
{
    if (rec_first(io)) return;
    uint32_t crc; long total;
    if (!file_crc(path, &crc, &total)) { outf(io, "@@ERR not found %s\n", path); return; }
    outf(io, "@@OK crc %08lx size %ld\n", (unsigned long)crc, total);
}


static bool audio_ready(const devctl_io_t *io)
{
    static bool inited;
    if (!inited) {
        esp_err_t e = audio_in_init(16000, 24);
        if (e != ESP_OK) { outf(io, "@@ERR audio_in_init %s\n", esp_err_to_name(e)); return false; }
        inited = true;
    }
    return true;
}

static volatile esp_err_t s_rec_err = ESP_OK;
static void on_rec_error(esp_err_t e) { s_rec_err = e; }

/* RECOPUS <seconds>: full recorder path, reports file, size and encode cost. */
static void cmd_recopus(const devctl_io_t *io, int seconds, bool wait)
{
    if (!audio_ready(io)) return;
    recorder_set_error_cb(on_rec_error);
    s_rec_err = ESP_OK;
    char path[48];
    esp_err_t e = recorder_start(path);
    if (e != ESP_OK) { outf(io, "@@ERR recorder_start %s\n", esp_err_to_name(e)); return; }
    outf(io, "@@STARTED %s\n", path);
    if (!wait) return;                       /* RECSTART: owner cuts power during recording */
    for (int i = 0; i < seconds && recorder_running(); i++) {
        vTaskDelay(pdMS_TO_TICKS(1000));
        if (i % 5 == 4) outf(io, "@@PROGRESS %d/%d s\n", i + 1, seconds);
    }
    bool failed_early = !recorder_running();
    e = recorder_stop();
    struct stat st; stat(path, &st);
    if (failed_early || s_rec_err != ESP_OK)
        outf(io, "@@ERR recording failed (%s) file %s %ld bytes\n", esp_err_to_name(s_rec_err), path, (long)st.st_size);
    else
        outf(io, "@@OK %s %ld bytes, %lu s, encode %lu us/frame, stop %s\n", path, (long)st.st_size,
             (unsigned long)recorder_elapsed_s(), (unsigned long)recorder_avg_encode_us(), esp_err_to_name(e));
}

/* What a paired computer may do without a cable. The rest erases, records or is for testing. */
static bool wireless_ok(const char *line)
{
    static const char *const ok[] = { "PING", "STATUS", "BAT", "INFO", "TIME ", "LS", "GET ", "CRC ", "SENT " };
    for (size_t i = 0; i < sizeof(ok) / sizeof(ok[0]); i++)
        if (strncmp(line, ok[i], strlen(ok[i])) == 0) return true;
    return false;
}

void devctl_handle(const devctl_io_t *io, char *line)
{
    if (io->wireless && line[0] && !wireless_ok(line)) { out(io, "@@ERR needs the cable\n"); return; }
    if (strcmp(line, "PING") == 0) {
        out(io, "@@PONG\n");
    } else if (strcmp(line, "STATUS") == 0) {
        outf(io, "@@OK status %s rec %s%s\n", esp_app_get_description()->version, recorder_running() ? recorder_path() : "-",
             ble_link_ready() ? " ble" : "");
    } else if (strcmp(line, "PAIR") == 0) {
        if (!ble_link_ready()) { out(io, "@@ERR bluetooth is off\n"); return; }
        ble_link_allow_pairing();
        outf(io, "@@OK pair %s\n", BLE_LINK_NAME);
    } else if (strcmp(line, "HEAP") == 0) {
        outf(io, "@@OK heap internal %u largest %u psram %u\n", (unsigned)heap_caps_get_free_size(MALLOC_CAP_INTERNAL),
             (unsigned)heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL), (unsigned)heap_caps_get_free_size(MALLOC_CAP_SPIRAM));
    } else if (strncmp(line, "SENT ", 5) == 0) {
        cmd_sent(io, line + 5);
    } else if (strcmp(line, "INFO") == 0) {
        if (storage_mount() != ESP_OK) out(io, "@@SD none\n");
        else outf(io, "@@SD ok total=%llu free=%llu\n", storage_total_bytes(), storage_free_bytes());
    } else if (strncmp(line, "LS", 2) == 0) {
        if (storage_mount() != ESP_OK) { out(io, "@@ERR sd mount failed\n"); return; }
        list_dir(io, line[2] == ' ' ? line + 3 : STORAGE_MOUNT, 2);
        out(io, "@@OK\n");
    } else if (strcmp(line, "FORMAT YES") == 0) {
        if (storage_mount() != ESP_OK) { out(io, "@@ERR sd mount failed\n"); return; }
        esp_err_t e = storage_format();
        outf(io, e == ESP_OK ? "@@OK formatted\n" : "@@ERR format %s\n", esp_err_to_name(e));
    } else if (strncmp(line, "REC ", 4) == 0) {
        int s = 0, g = 24;
        sscanf(line + 4, "%d %d", &s, &g);
        if (s <= 0 || s > 600) { out(io, "@@ERR seconds 1..600\n"); return; }
        if (storage_mount() != ESP_OK) { out(io, "@@ERR sd mount failed\n"); return; }
        cmd_rec(io, s, g);
    } else if (strncmp(line, "TIME ", 5) == 0) {
        struct tm t = {0};
        if (sscanf(line + 5, "%d %d %d %d %d %d %d", &t.tm_year, &t.tm_mon, &t.tm_mday,
                   &t.tm_hour, &t.tm_min, &t.tm_sec, &t.tm_wday) != 7) { out(io, "@@ERR TIME y m d h m s wday\n"); return; }
        t.tm_year -= 1900; t.tm_mon -= 1;
        esp_err_t e = ext_rtc_set(&t);
        struct tm r; esp_err_t g = ext_rtc_get(&r);
        outf(io, e == ESP_OK && g == ESP_OK ? "@@OK rtc %04d-%02d-%02d %02d:%02d:%02d\n" : "@@ERR rtc %04d-%02d-%02d %02d:%02d:%02d\n",
             r.tm_year + 1900, r.tm_mon + 1, r.tm_mday, r.tm_hour, r.tm_min, r.tm_sec);
    } else if (strncmp(line, "RECOPUS ", 8) == 0) {
        int sec = atoi(line + 8);
        if (sec <= 0 || sec > 7200) { out(io, "@@ERR seconds 1..7200\n"); return; }
        if (storage_mount() != ESP_OK) { out(io, "@@ERR sd mount failed\n"); return; }
        cmd_recopus(io, sec, true);
    } else if (strcmp(line, "RECSTART") == 0) {
        if (storage_mount() != ESP_OK) { out(io, "@@ERR sd mount failed\n"); return; }
        cmd_recopus(io, 0, false);
    } else if (strncmp(line, "FAILAFTER ", 10) == 0) {
        recorder_debug_fail_after((size_t)atol(line + 10));
        out(io, "@@OK fail-after set\n");
    } else if (strcmp(line, "BAT") == 0) {
        outf(io, "@@OK bat %lu mV %u%%\n", (unsigned long)power_battery_mv(), power_battery_pct());
    } else if (strcmp(line, "BATLOG ON") == 0) {
        out(io, batlog_on() ? "@@OK batlog on\n" : "@@ERR cannot write to the card\n");
    } else if (strcmp(line, "BATLOG OFF") == 0) {
        char kept[48];
        if (batlog_off(kept, sizeof(kept))) outf(io, "@@OK batlog kept as %s\n", kept);
        else out(io, "@@ERR batlog is not on\n");
    } else if (strncmp(line, "CRC ", 4) == 0) {
        cmd_crc(io, line + 4);
    } else if (strncmp(line, "GET ", 4) == 0) {
        cmd_get(io, line + 4);
    } else if (line[0]) {
        outf(io, "@@ERR unknown command: %s\n", line);
    }
}

void devctl_run(void)
{
    usb_serial_jtag_driver_config_t cfg = { .rx_buffer_size = 1024, .tx_buffer_size = 16384 };
    usb_serial_jtag_driver_install(&cfg);
    esp_log_level_set("*", ESP_LOG_WARN);
    storage_mount();   /* best effort; commands retry */
    char line[200];
    out(&s_usb, "@@READY\n");
    while (1) {
        read_line(line, sizeof(line));
        devctl_handle(&s_usb, line);
    }
}
