# Voice note taker on the Waveshare ESP32-S3-ePaper-1.54 — design

Date: 2026-12-14
Status: reviewed, awaiting owner approval

## 1. Intent

Turn the Waveshare ESP32-S3-ePaper-1.54 board into a pocket voice recorder for
conversations and meetings. The owner presses a button to start recording,
presses again to stop, and later gets a written note on their Windows laptop:
a summary in French, key points, action items, and the full transcript.

Conversations mix French and English, sometimes within the same recording.
Typical recording: ~30 min conversation; meetings 1h30–2h at most.

The board is only the recorder. All the heavy work (speech-to-text, summary)
happens on the laptop.

## 2. Goals

- One-button recording: short press of the BOOT button toggles recording on/off.
- Clear on-screen state at all times (idle / recording / uploading / problem).
- Recordings saved to the microSD card, one file per recording, compressed (Opus).
- No recording is ever lost: survives power loss mid-recording, failed transfers,
  laptop being away for days.
- Automatic transfer over Bluetooth Low Energy to the laptop when it is in range.
- Laptop turns each recording into a Markdown note: French summary, key points,
  action items, full transcript as spoken (FR/EN) with timestamps.
- Works on the owner's 400 mAh battery for at least one 2 h meeting per charge.

## 3. Non-goals (v1)

- Telling speakers apart (diarization). Wanted later as an option; the laptop
  pipeline must be structured so a diarization step can be inserted between
  transcription and summary without rework.
- Wi-Fi transfer (possible later; BLE is enough for these file sizes).
- Phone app, cloud sync, live transcription, playback on the device, reading
  notes on the device screen.
- Speaker output (the amplifier stays disabled).

## 4. Anti-goals (failure even if it "works")

- Losing or corrupting a recording.
- Owner unsure whether it is recording (missed the start of a meeting).
- A summary that invents content not in the transcript, or comes out in English.
- Transfer running during recording and degrading the audio.
- Anyone other than the owner's laptop able to pull recordings over BLE.

## 5. Hardware facts (from Waveshare docs, verify on schematic)

- ESP32-S3; **board revision unknown**: V1 = 4 MB flash / 2 MB PSRAM,
  V2 = 8 MB / 8 MB. Firmware must fit and run on V1 (the stricter case).
  Waveshare says their examples are not interchangeable between revisions —
  determine revision first (flash size via `esptool flash_id`).
- Audio codec ES8311 on I2S: MCLK GPIO14, SCLK GPIO15, LRCK GPIO38,
  mic data ASDOUT GPIO16, DSDIN GPIO45. PA enable listed on GPIO18 and GPIO42
  (ambiguous), PA CTRL GPIO46 → keep amp off. Microphone part not documented.
- E-paper 200×200 B/W, SPI: BUSY 8, RST 9, DC 10, CS 11, SCLK 12, SDI 13,
  panel power enable GPIO6. Full refresh ~2 s, partial ~0.3 s.
- microSD: CLK 39, MISO 40, MOSI 41; CS pin not listed (find in schematic /
  Waveshare examples). FAT32.
- RTC PCF85063: SDA 47, SCL 48, INT 5.
- Battery ADC GPIO4; battery/power-hold control GPIO17 (community firmware
  drives it high at boot to stay powered on battery — confirm).
- Buttons: PWR (hold = on/off, hardware), BOOT (GPIO0, usable as input after boot).
- USB-C native USB (shows as COM15 + JTAG on this laptop). BLE 5.
- Battery: 400 mAh LiPo.

## 6. Approaches considered

**A. Own ESP-IDF firmware + Python laptop service — CHOSEN.**
Firmware written for exactly this flow, using Espressif components for the
codec (esp_codec_dev) and Opus encoding, NimBLE for BLE. Borrows ideas from
Pika_note (checksum-protected incremental sync) and the rbustos567 voice
client (I2S capture, button handling, GPIO17 power latch). Works on V1 or V2.
More upfront work, but every part is understood and fixable.

**B. Fork Pika_note** (zaera/Pika_note: hold-to-record, SD, BLE sync to an
Android app). Faster to a first recording, but V2-only, license unclear from
its README, protocol designed for Android, and we would be reshaping someone
else's design. Rejected.

**C. Arduino / PlatformIO from scratch.** Simpler for small sketches but
weaker support for Opus encoding and efficient large BLE transfers. Dropped.

## 7. Design

### 7.1 Overall flow

```
[BOOT press] → record (ES8311 → I2S → Opus) → SD card file
      ↓ (when not recording and laptop in range)
BLE transfer → laptop receiver → Whisper (FR/EN text) → Claude (French note) → notes folder
```

### 7.2 Device firmware (ESP-IDF v5.x, C)

**Button.** BOOT/GPIO0, debounced. Short press toggles recording. Ignore
presses within ~1 s of the last toggle (prevents accidental double toggles).
Screen updates immediately on each toggle so the owner sees it took.

**Audio.** 16 kHz, mono, 16-bit from the ES8311 mic, microphone gain tuned
during the mic test. Encoded on-device to Opus (voice mode, ~16–24 kbps; final
bitrate chosen after listening tests, target ≈ 7 MB/hour).

**Files.** One file per recording on SD, named by start time from the RTC,
e.g. `/rec/20261214_140203.opus`. Container must be readable by ffmpeg/Whisper
on the laptop **and** recoverable if power is lost mid-recording (e.g. Ogg Opus
with pages flushed regularly, or length-prefixed Opus packets plus a laptop
converter — builder's choice, but the power-loss test in §9 must pass).
Data is flushed to the card at least every few seconds.

**Upload state.** Each recording has a status: pending / uploaded. Status is
persisted on the SD card (e.g. a small index file or moving files to
`/rec/uploaded/`). A file becomes "uploaded" only after the laptop confirms a
matching checksum. Nothing is deleted automatically in v1.

**Screen (200×200).** Partial refresh for state changes; full refresh
occasionally to clear ghosting (not while recording if avoidable).

```
 Idle                     Recording                Uploading
┌──────────────────┐     ┌──────────────────┐     ┌──────────────────┐
│ ● PRÊT     🔋 82%│     │ ⏺ REC      🔋 81%│     │ ⇪ ENVOI    🔋 80%│
│                  │     │                  │     │                  │
│  Appuyer pour    │     │    ██ 04:12      │     │  Note 2 / 3      │
│  enregistrer     │     │                  │     │  ▓▓▓▓▓░░░ 62%    │
│                  │     │ Appuyer = stop   │     │                  │
│ 3 en attente     │     │                  │     │                  │
└──────────────────┘     └──────────────────┘     └──────────────────┘
```

Also: low battery warning, SD missing/full/error (recording refused, clearly
shown). Recording timer refreshes about once a minute. UI language on device:
builder's call (French shown above as a proposal).

**Clock.** RTC keeps time; the laptop sets it at every BLE connection.

**BLE.** NimBLE, custom GATT service:
- control characteristic: list pending recordings (name, size, checksum),
  request a file from an offset, confirm receipt, set time, report battery;
- data characteristic: file chunks via notifications, large MTU, 2M PHY when
  the laptop supports it.
- Transfers resume from the last offset after a disconnect.
- Security: bonding with the owner's laptop; the board serves files only to a
  bonded peer. Pairing mode entered deliberately (method is builder's call,
  e.g. a long press of BOOT at boot).
- No transfer while recording; pressing record during an upload pauses the
  upload immediately.

**Power.** Hold power on at boot (GPIO17, confirm). Speaker amp off.
*Designer's call (owner did not specify charging habits):* design for
**at least one week of standby that still leaves enough charge for a 2 h
recording.** So: deep sleep after a short idle period **even when files are
pending**, waking on a timer to advertise in short bursts for the laptop
(and right away after a recording stops). Below a battery reserve threshold,
stop advertising and keep the charge for recording; show this on screen.
Exact timings are builder's call, guided by the battery measurement (§8 step 2).

**Waking and recording.** *Designer's call:* a BOOT press while in deep sleep
**starts recording immediately** (not just wake), and REC must appear within
~1 s from deep sleep (keep display state in RTC memory to allow a partial
refresh). From fully off (PWR), cold boot is allowed to take longer; the
screen shows "starting…" then REC.

### 7.3 Laptop service (Windows, Python)

A small background program that starts with Windows:

1. **Receiver** (Python + `bleak`): finds the bonded board, downloads pending
   files, verifies checksums, confirms receipt, sets the board clock. Saves
   audio to `<notes folder>/audio/`.
2. **Transcription:** `faster-whisper` locally, model `large-v3-turbo`
   (or `large-v3` if quality demands), CPU int8 unless a GPU is usable.
   Must handle French/English switching within one recording (per-segment
   language detection, e.g. faster-whisper's multilingual mode) — verify on a
   real mixed recording. Output: timestamped segments.
   **Owner decisions:** transcription stays local — no cloud speech-to-text,
   audio never leaves the laptop. Turnaround target: the note is ready within
   ~2 h after the recording reaches the laptop (for a 2 h meeting). Pick the
   most accurate model that meets that on this laptop. Imperfect mid-sentence
   switching is tolerable; "pass" for §9 = both languages come out as the
   language spoken (not translated), and the transcript is good enough for an
   accurate summary.
3. *(Future slot: diarization, e.g. pyannote, between steps 2 and 4.)*
4. **Summary:** Claude Code in headless mode (`claude -p`), using the owner's
   existing Claude login — no separate API key. **Owner decision:** use the
   most capable Claude model on the owner's plan, set explicitly with
   `--model` (not the default), and make it a config setting so it can be
   upgraded. Prompt requires: French
   output; only content present in the transcript; sections below. Transcripts
   up to ~2 h fit in one request.
5. **Note:** Markdown file in the notes folder, named
   `YYYY-MM-DD HHhMM - <titre court>.md`:

```
# <titre généré> — 2026-12-14 14:02 (1h12)

## Résumé
## Points clés
## Actions à faire   (qui / quoi / quand, si mentionné)
## Transcription complète   ([hh:mm:ss] texte tel que parlé, FR/EN)
```

Processing is queued and resumable: if the laptop shuts down mid-way, it
continues on next start; a failed step is retried and logged, and audio is
never deleted. Notes folder location: builder's proposal, owner confirms
(default proposal: `Documents\Notes vocales`).

## 8. Build order (each step proves something before the next)

0. **Setup + facts:** install ESP-IDF (brings esptool + Python), read flash
   size → board revision; find SD CS and PA pins from schematic/examples.
1. **Mic test (go/no-go):** record ~1 min raw WAV to SD, copy to laptop,
   listen, at table distance and far end of a room. Tune gain. If the mic is
   unusable, stop and revisit (external I2S mic on the header).
2. **Battery measurement:** current draw while recording, idle, advertising;
   confirm ≥ 2 h recording on 400 mAh.
3. **Recorder:** button + screen states + Opus files on SD + RTC naming +
   power-loss safety.
4. **BLE transfer** + laptop receiver (bonding, resume, checksums).
5. **Pipeline:** Whisper + Claude → Markdown note.
6. **Polish:** sleep/power tuning, error screens, auto-start on Windows.

The SD card may be formatted (owner OK'd), after checking what is on it.

## 9. Acceptance checks

- Press → screen shows REC within ~1 s; press → stops; 2 h recording completes
  on battery.
- Pull power mid-recording → audio up to the last few seconds is recoverable.
- Laptop away for several recordings → all upload later, none lost.
- Interrupt BLE mid-transfer → resumes, checksum matches.
- Mixed FR/EN test recording → transcript keeps both languages correctly;
  summary entirely in French, with no invented facts.
- A non-bonded BLE device cannot list or download recordings.

## 10. Left to the builder

Exact Opus bitrate and container, BLE UUIDs and chunk protocol, sleep
timings, pairing gesture, device UI wording, Whisper model size (based on
speed on this laptop), project layout, Claude prompt wording.

## 11. Note on use

Recording private conversations without consent is illegal in France (and
elsewhere). Using the device with consent of the people recorded is the
owner's responsibility.
