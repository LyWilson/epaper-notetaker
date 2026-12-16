# Plan 1 — Device bring-up and recorder firmware

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The board records to SD as Ogg Opus files on a BOOT-button toggle, shows its state on the e-paper screen, and survives power loss — proven on real hardware, after a mic go/no-go test.

**Architecture:** One ESP-IDF v5.x C project in `firmware/`. Small modules with one job each (power, button, audio in, Opus/Ogg writer, storage, RTC, display, UI) wired by a state machine in `main.c`. Pure logic (Ogg pages, filenames, state machine) is plain C with no hardware calls so it can be unit-tested on the board with a Unity test app.

**Tech Stack:** ESP-IDF v5.4 (or latest v5.x stable), `espressif/esp_codec_dev` (ES8311), `espressif/esp_audio_codec` (Opus encoder), SDSPI + FATFS, Unity; Python 3.12 + pyserial for host tools.

**Spec:** `<repo>\docs\specs\2026-12-14-voice-notetaker-design.md` (read §5, §7.2, §8, §9).

## Global Constraints

- Not a git repo and the owner does not want commits: **no commit steps**. Work stays in `<repo>\`.
- Must fit and run on board **V1: 4 MB flash / 2 MB PSRAM** even if the board turns out to be V2.
- Board is on **COM15** (`VID_303A&PID_1001`).
- Audio: **16 kHz, mono, 16-bit** input; Opus voice mode, start at **20 kbps** (target ≈ 7 MB/hour; final value set in Task 2 listening test).
- Files: `/sdcard/rec/YYYYMMDD_HHMMSS.opus` (Ogg Opus). Uploaded files later move to `/sdcard/rec/up/` (Plan 3). **Nothing is ever deleted by firmware.**
- Data flushed + `fsync` to SD **at least every 5 s** while recording.
- BOOT (GPIO0) short press toggles recording; ignore presses within **1000 ms** of the last toggle.
- REC must be on screen within **~1 s** of the press (from awake or deep sleep).
- Speaker amplifier always **off**.
- Device UI text in French: `PRÊT`, `REC`, `ENVOI`, `Appuyer pour enregistrer`, `Appuyer = stop`, `en attente`, `Carte SD absente`, `Carte SD pleine`, `Batterie faible`, `Démarrage…`.
- SD card may be formatted FAT32 **only after listing its contents to the owner first**.

## Review Focus

1. **SD card missing or unreadable when BOOT is pressed** → recording refused, screen shows `Carte SD absente`, no crash; inserting the card and pressing again works. (Task 5 `test_sd_missing_refuses` + owner check.)
2. **Power lost mid-recording** → file plays in ffmpeg up to within ~5 s of the cut. (Task 3 `test_truncated_file_valid_prefix` + Task 4 Step 3.)
3. **RTC never set / reset to 2000-01-01** → filenames still unique; a second recording with the same timestamp must not overwrite the first. (Task 3 `test_filename_collision`.)
4. **Button pressed while the e-paper is refreshing** (0.3–2 s busy) → press not lost; toggle still happens and screen catches up. (Task 5 `test_press_during_refresh`.)
5. **SD card fills up mid-recording** → recording stops cleanly, file closed and playable, screen shows `Carte SD pleine`. (Task 5 `test_write_error_stops_cleanly` + Task 4 Step 4.)

---

## File structure

```
firmware/
  CMakeLists.txt  sdkconfig.defaults  partitions.csv
  main/
    CMakeLists.txt  idf_component.yml
    board.h          pin map (spec §5 + facts found in Task 1)
    power.c/.h       power-hold latch, amp off, battery %, deep sleep
    button.c/.h      BOOT debounce → event queue
    audio_in.c/.h    ES8311 + I2S capture, 16 kHz mono
    ogg_opus.c/.h    pure: Ogg page writer + OpusHead/OpusTags (no IDF deps)
    recorder.c/.h    audio_in → Opus encode → ogg_opus → file, fsync every 5 s
    storage.c/.h     SD mount, free space, list pending
    rec_name.c/.h    pure: filename from time + collision suffix
    rtc.c/.h         PCF85063 read/set
    epd.c/.h         200x200 e-paper driver (ported from Waveshare example)
    ui.c/.h          screens: idle / rec / error
    app_sm.c/.h      pure: state machine (events in → actions out)
    main.c           wiring + tasks
  test_app/          Unity test app running pure-module tests on the board
tools/
  serial_grab.py     receive a file streamed over USB serial
  findings.md        hardware facts discovered along the way
```

---

### Task 1: Toolchain, board revision, missing pin facts

**Files:**
- Create: `tools/findings.md`, `firmware/main/board.h`

**Interfaces:**
- Produces: `board.h` macros used by every later task: `PIN_I2S_MCLK 14, PIN_I2S_BCLK 15, PIN_I2S_WS 38, PIN_I2S_DIN 16, PIN_I2S_DOUT 45, PIN_I2C_SDA 47, PIN_I2C_SCL 48, PIN_RTC_INT 5, PIN_EPD_BUSY 8, PIN_EPD_RST 9, PIN_EPD_DC 10, PIN_EPD_CS 11, PIN_EPD_SCK 12, PIN_EPD_MOSI 13, PIN_EPD_PWR 6, PIN_SD_CLK 39, PIN_SD_MISO 40, PIN_SD_MOSI 41, PIN_SD_CS <found>, PIN_BAT_ADC 4, PIN_PWR_HOLD 17, PIN_PA_EN <found>, PIN_BUTTON 0`, plus `BOARD_REV` (1 or 2) and `ES8311_I2C_ADDR`.

- [ ] **Step 1:** Install Python 3.12 (`winget install Python.Python.3.12`) and ESP-IDF v5.x via the Espressif Installation Manager. Verify: `idf.py --version` prints `ESP-IDF v5.`… and `python --version` prints `3.12`.
- [ ] **Step 2:** Run `esptool.py --port COM15 flash_id`. Record detected flash size: 4MB → `BOARD_REV 1`, 8MB → `BOARD_REV 2`.
- [ ] **Step 3:** Back up the factory firmware before anything is flashed: `esptool.py --port COM15 read_flash 0 ALL tools/factory_backup.bin`. Verify file size equals flash size.
- [ ] **Step 4:** Clone `https://github.com/waveshareteam/ESP32-S3-ePaper-1.54` into `ref/waveshare/` (reference only — do not run its scripts) and get the board schematic. Record in `findings.md`, citing the source file for each: SD CS pin (or whether SD uses SDMMC 1-bit), which of GPIO18/42 is PA enable and its active level, whether GPIO17 must be driven high to stay on battery, ES8311 I2C address, the e-paper controller and init sequence to port, the example matching **this** board revision.
- [ ] **Step 5:** Write `board.h` from the facts. Done when every macro has a value and each found value is cited in `findings.md`.

### Task 2: Mic test (GO / NO-GO gate)

**Files:**
- Create: `firmware/` project skeleton, `main/audio_in.c/.h`, `main/power.c/.h` (latch + amp off only), `main/storage.c/.h` (mount + list), `tools/serial_grab.py`
- Temporary: `main/main.c` in mic-test mode

**Interfaces:**
- Produces: `esp_err_t audio_in_init(int sample_rate_hz, int mic_gain_db);` `int audio_in_read(int16_t *buf, size_t samples, TickType_t timeout);` (returns samples read) `void audio_in_deinit(void);` `void power_init(void);` (hold latch on, amp off) `esp_err_t storage_mount(void);` `bool storage_present(void);` `uint64_t storage_free_bytes(void);`
- Serial file wire format (reused by Tasks 3–4): line `@@FILE <name> <size>\n`, then `<size>` raw bytes, then line `@@END <crc32-hex>\n` (zlib CRC-32).

- [ ] **Step 1:** Before writing anything, list the SD card's contents over serial and **show them to the owner**. Only with the owner's OK, format FAT32. Verify a test file write/read round-trips.
- [ ] **Step 2:** Mic-test `main.c`: on boot, record 60 s to `/sdcard/mictest_<gain>.wav` (16 kHz mono 16-bit WAV), then stream it with the wire format. Start at mic gain 24 dB.
- [ ] **Step 3:** Run `python tools/serial_grab.py COM15 recordings/`. Expected: `saved mictest_24.wav (1920044 bytes), crc ok`.
- [ ] **Step 4 (owner check):** Owner records (a) at arm's length, (b) from ~2 m / across a table, (c) mixed French and English, and listens. Tune gain (18/30/36 dB) until speech is clear and peaks stay below −1 dBFS (`ffmpeg -i f.wav -af volumedetect -f null -`).
- [ ] **Step 5 (gate):** Record the chosen gain in `findings.md`. **If speech at 2 m is not intelligible at any gain: STOP and report to the owner** (fallback idea: external I2S mic on the header).
- [ ] **Step 6:** Bitrate pick: `ffmpeg -i mictest.wav -c:a libopus -application voip -b:a {16k,20k,24k} t_{rate}.opus`; owner picks the lowest clear one. Record in `findings.md` as the firmware default.

### Task 3: Pure modules — Ogg Opus writer and filenames

**Files:**
- Create: `main/ogg_opus.c/.h`, `main/rec_name.c/.h`, `test_app/` (Unity app compiling these sources), `test_app/main/test_ogg_opus.c`, `test_app/main/test_rec_name.c`

**Interfaces:**
- Produces:
  - `typedef int (*ogg_write_fn)(void *ctx, const uint8_t *data, size_t len);` (0 ok, -1 error)
  - `void ogg_opus_begin(ogg_opus_t *o, ogg_write_fn w, void *ctx, uint32_t serial, uint32_t input_rate_hz);` writes OpusHead page (BOS) + OpusTags page (vendor `"epaper-notetaker"`).
  - `int ogg_opus_packet(ogg_opus_t *o, const uint8_t *pkt, size_t len, uint32_t samples_48k);` buffers; emits a page at 50 packets (1 s of 20 ms frames) or before exceeding 255 segments.
  - `int ogg_opus_flush(ogg_opus_t *o);` emits the partial page now.
  - `int ogg_opus_end(ogg_opus_t *o);` emits final page with EOS.
  - `uint32_t ogg_crc32(const uint8_t *d, size_t n);` (poly 0x04C11DB7, unreflected, init 0, as in the Ogg spec).
  - `void rec_name_make(char out[48], const struct tm *t, bool (*exists)(const char *path));` → `/sdcard/rec/YYYYMMDD_HHMMSS.opus`, else `_2`, `_3`… suffix.
- Granule positions in 48 kHz units (20 ms frame = 960), pre-skip 312.

- [ ] **Step 1: Write failing tests**
  - `test_crc_matches_reference`: take the first audio page of Task 2's `t_20k.opus` (ffmpeg-made), embed as a C array, zero its CRC field (bytes 22–25), `ogg_crc32` equals the original stored value.
  - `test_head_pages`: after `begin`, output starts `"OggS"`, page 0 header type has BOS (0x02) and contains `"OpusHead"`, version 1, channel count 1, input rate 16000; page 1 contains `"OpusTags"`.
  - `test_page_every_50_packets`: 120 packets of 40 bytes → exactly 2 audio pages before flush; second page granule = 100×960.
  - `test_end_sets_eos`: final page has EOS (0x04); page sequence numbers contiguous from 0.
  - `test_truncated_file_valid_prefix`: 300 packets, flush every 50, cut the output at an arbitrary byte inside the last page → every complete page before the cut re-validates its CRC.
  - `test_filename_basic`: 2026-12-14 14:02:03 → `/sdcard/rec/20261214_140203.opus`.
  - `test_filename_collision`: `exists` true for base and `_2` → ends with `_3.opus`.
- [ ] **Step 2:** `cd firmware/test_app && idf.py -p COM15 flash monitor`. Expected: build fails / tests FAIL.
- [ ] **Step 3:** Implement `ogg_opus.c` and `rec_name.c` (no IDF headers in either).
- [ ] **Step 4:** Re-run. Expected: `7 Tests 0 Failures 0 Ignored`.

### Task 4: Recorder pipeline

**Files:**
- Create: `main/recorder.c/.h`, `main/rtc.c/.h`

**Interfaces:**
- Consumes: Task 2 `audio_in_*`, `storage_*`; Task 3 `ogg_opus_*`, `rec_name_make`.
- Produces:
  - `esp_err_t rtc_init(void); esp_err_t rtc_get(struct tm *t); esp_err_t rtc_set(const struct tm *t); bool rtc_valid(void);` (false if oscillator-stop flag set or year < 2025).
  - `esp_err_t recorder_start(char out_path[48]);` opens the file and starts a task: read 320 samples (20 ms) → Opus encode (bitrate from `findings.md`, VOIP, complexity 5) → `ogg_opus_packet`; every 5 s `ogg_opus_flush` + `fflush` + `fsync`.
  - `esp_err_t recorder_stop(void);` drains, `ogg_opus_end`, closes; returns within 500 ms.
  - `uint32_t recorder_elapsed_s(void);`
  - `void recorder_set_error_cb(void (*cb)(esp_err_t err));` fired on write failure / SD full, after the recorder has closed the file.

- [ ] **Step 1:** Temporary `main.c`: record 30 s via `recorder_start/stop`, stream the file with the wire format.
- [ ] **Step 2:** `ffprobe` shows `opus`, mono, duration 30 ± 0.2 s; owner confirms clarity matches the Task 2 pick.
- [ ] **Step 3: Power-loss check:** start recording, cut power after ~20 s (no battery attached), reboot, stream the file. Expected: `ffprobe` reads it, duration ≥ 15 s.
- [ ] **Step 4: Write-error check:** with a test Kconfig flag that makes the write path fail after N bytes, the error callback fires and the file plays up to the failure.
- [ ] **Step 5:** CPU load during recording (`vTaskGetRunTimeStats`) recorded in `findings.md`; must be < 50 % of one core, else lower Opus complexity.

### Task 5: Button, display, UI, state machine

**Files:**
- Create: `main/button.c/.h`, `main/epd.c/.h`, `main/ui.c/.h`, `main/app_sm.c/.h`, `test_app/main/test_app_sm.c`; Modify: `main/main.c` (final wiring)

**Interfaces:**
- Produces:
  - `typedef enum { EV_PRESS, EV_SD_ERROR, EV_SD_FULL, EV_TICK_MINUTE, EV_BAT_LOW, EV_REFRESH_DONE, EV_IDLE_TIMEOUT } app_event_t;`
  - `typedef enum { ST_IDLE, ST_RECORDING, ST_ERROR } app_state_t;` (Plan 3 adds `ST_UPLOADING`)
  - `typedef enum { SCR_IDLE, SCR_REC, SCR_SD_MISSING, SCR_SD_FULL, SCR_BAT_LOW, SCR_BOOTING } ui_screen_t;`
  - `typedef struct { bool sd_present; bool display_busy; uint8_t bat_pct; uint16_t pending; } app_inputs_t;`
  - `typedef struct { bool start_rec, stop_rec, redraw, sleep; ui_screen_t screen; } app_actions_t;`
  - `app_actions_t app_sm_step(app_sm_t *sm, app_event_t ev, uint32_t now_ms, const app_inputs_t *in);` — pure.
  - `void button_init(QueueHandle_t q);` posts `EV_PRESS` on debounced (30 ms) falling edge of GPIO0.
  - `void epd_init(void); void epd_draw(const uint8_t fb[5000], bool partial); bool epd_busy(void); void epd_sleep(void);`
  - `typedef struct { uint8_t bat_pct; uint16_t pending; uint32_t rec_s; } ui_data_t;` `void ui_render(ui_screen_t s, const ui_data_t *d, uint8_t fb[5000]);` per the spec §7.2 mockups.

- [ ] **Step 1: Write failing tests** (`test_app_sm.c`):
  - `test_press_idle_starts`: IDLE + PRESS (sd_present) → `start_rec`, `redraw`, `SCR_REC`, state RECORDING.
  - `test_press_recording_stops`: RECORDING + PRESS ≥ 1000 ms after start → `stop_rec`, `SCR_IDLE`, IDLE.
  - `test_press_within_1s_ignored`: press 600 ms after a toggle → all actions false.
  - `test_press_during_refresh`: PRESS with `display_busy` → `start_rec` true, `redraw` false; then REFRESH_DONE → `redraw` true with `SCR_REC`.
  - `test_sd_missing_refuses`: PRESS with `sd_present=false` → no `start_rec`, `SCR_SD_MISSING`, ERROR; next PRESS with card → starts.
  - `test_write_error_stops_cleanly`: RECORDING + SD_FULL → `stop_rec`, `SCR_SD_FULL`.
  - `test_minute_tick_redraws_only_when_recording`: TICK_MINUTE in IDLE → no redraw; in RECORDING → redraw.
- [ ] **Step 2:** Run test app. Expected: new tests FAIL.
- [ ] **Step 3:** Implement `app_sm.c`, then `button.c`, `epd.c` (init/LUT from the Waveshare example for this revision), `ui.c` (a bitmap font that includes French accents, e.g. a Latin-1 u8g2 or LVGL-converted font), final `main.c`.
- [ ] **Step 4:** Run test app. Expected: `14 Tests 0 Failures`.
- [ ] **Step 5 (owner check):** press → `REC` within ~1 s; timer updates each minute; press → `PRÊT` with `1 en attente`; SD removed + press → `Carte SD absente`; reinsert + press → records. Note results in `findings.md`.

### Task 6: Power — battery, sleep, wake-to-record, 2 h endurance

**Files:**
- Modify: `main/power.c/.h`, `main/main.c`, `main/epd.c`

**Interfaces:**
- Produces: `uint8_t power_battery_pct(void);` (GPIO4 ADC, 10-sample average, linear 3.30 V = 0 % … 4.15 V = 100 %, divider ratio from `findings.md`) `bool power_woke_from_button(void);` `void power_deep_sleep(uint32_t timer_wake_s);` (ext0 on GPIO0 low; timer wake 0 = none; Plan 3 uses the timer). Last framebuffer kept in `RTC_DATA_ATTR` for partial refresh after wake.

- [ ] **Step 1:** Battery % within ±10 % of a multimeter reading at full and at ~3.7 V.
- [ ] **Step 2:** Deep sleep after **2 min** idle. BOOT wake → `power_woke_from_button()` → start recording immediately, partial-refresh `REC`. Owner stopwatch: ≤ ~1 s.
- [ ] **Step 3:** Cold boot via PWR: `Démarrage…` then `PRÊT`; a press during boot is captured and starts recording when ready.
- [ ] **Step 4: Current measurement** (USB power meter or meter in the battery line): recording, idle-awake, deep sleep → `findings.md`, with computed recording hours on 400 mAh. **Gate: ≥ 2 h (target ≥ 2.5 h).** If missed, report to the owner before Plan 3.
- [ ] **Step 5: Endurance (owner):** full charge, record 2 h on battery → completes, file plays, battery > 15 % at the end.
- [ ] **Step 6:** < 15 % shows `Batterie faible`; < 5 % refuses new recordings and stops an ongoing one cleanly.

---

**Done when:** Tasks 2–6 checks pass and `findings.md` holds board revision, pins, mic gain, Opus bitrate, CPU load and current figures. Plan 3 (BLE transfer) is written next, against this code.
