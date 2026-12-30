<p align="center"><img src="tools/assets/dashboard_preview.png" width="128" alt="icon"></p>

# E-paper Notes

Turns a **Waveshare ESP32-S3-ePaper-1.54** board into a pocket voice recorder, and its recordings
into notes you can search: a summary, a to-do list and the full transcript. Made for students and
anyone who wants to stop forgetting things. Speech can switch between French and English.

<p align="center"><img src="docs/images/app.png" width="760" alt="The app: list of notes on the left, summary and to-dos on the right"></p>

1. Press **BOOT** to record, press again to stop. The e-paper screen shows the state.
2. Plug the recorder into your computer, or pair it once and leave the cable at home: recordings are
   copied on their own over Bluetooth, and faster over USB.
3. Read the note, tick off the to-dos, or search for anything that was said and jump to that moment.

## Get started

**App:** download it from the [latest release](https://github.com/LyWilson/epaper-notetaker/releases/latest).
Windows is the main version. macOS (Apple Silicon) and Linux are experimental: they are built and
tested automatically, but not yet tried with a real recorder.

**Recorder:** install or update it from your browser on the
[install page](https://lywilson.github.io/epaper-notetaker/) (Chrome or Edge, no tools needed).

On first start the app downloads its speech model (0.7 GB) and, if you want free summaries, a small
AI (2.2 GB). After that it works offline.

| | Runs where | Notes |
|---|---|---|
| Transcription: Parakeet (default) | your computer | fast; French, English and 23 other European languages |
| Transcription: Whisper | your computer | slower; about 100 languages; can skip sentences when people switch language |
| Summaries: Ministral 3 (default) | your computer | free; needs about 4 GB of free memory; simpler notes |
| Summaries: Claude, with your own API key | Anthropic | better notes; the transcript text is sent, never the audio |
| Summaries: Claude Code | Anthropic | for people who already use the `claude` command |

Automatic transcripts and summaries contain mistakes. Where someone spoke but no words came out, the
note says so and lets you play that moment. Check dates and figures against the transcript.

**Tell people before you record them.** Many schools, workplaces and countries require their permission.

On Linux, your user must be allowed to use serial ports: `sudo usermod -aG dialout $USER`, then log in again.

## The recorder

- Hold **PWR** 2 s to switch off (the screen shows `Éteint`).
- One charge records for about 5 hours (measured once, 400 mAh battery). When the battery is empty, the recorder saves the recording,
  shows `Batterie faible` and switches itself off.
- Audio is saved on the SD card as Ogg Opus (16 kHz mono, 20 kbps, about 9 MB per hour).
- Once the app has a verified copy, the recording moves to the `/sent` folder of the card and the
  `à envoyer` count goes down. Nothing is deleted from the card.
- **Bluetooth:** plug the recorder in once and choose *Recorder → Pair over Bluetooth* in the app. Pairing is
  only accepted for a minute after that click, so nobody else can connect. The cable is used whenever it is
  plugged in, even halfway through a copy. Recording always comes first: copies pause until it is over.
- Next: deep sleep and wake-to-record
  (see `docs/specs/2026-12-14-voice-notetaker-design.md`).

## Repository layout

| Path | What |
|---|---|
| `app/core/` | Rust library: recorder protocol (USB and Bluetooth), transcription, summaries, searchable library |
| `app/src-tauri/`, `app/ui/` | Desktop app (Tauri 2) and its window (plain HTML, CSS and JavaScript) |
| `site/` | Browser install page for the recorder |
| `.github/workflows/` | Tests on every change; installers and firmware on every `v*` tag |
| `firmware/` | ESP-IDF 5.5 firmware: recorder, Ogg Opus writer, e-paper UI, button/power handling |
| `firmware/test_app/` | Unity tests that run on the board (Ogg pages, file names, UI state machine) |
| `laptop/` | Earlier Python service, replaced by the app; still works |
| `tools/dashboard.py` | Earlier local web page for downloads, replaced by the app |
| `tools/devctl.py` | Command-line access to the board's USB console (list, get, set clock, test recordings) |
| `tools/battery.py` | Measures how long the battery lasts, from a log the recorder keeps on its card |
| `tools/gen_font.py`, `tools/make_icon.py` | Generate the bitmap fonts and the dashboard icon |
| `tools/findings.md` | Hardware notes: pin map, mic levels, measurements |
| `docs/` | Design and implementation plans |

## Build the app

Requires [Rust](https://rustup.rs) and CMake; on Linux also the
[Tauri packages](https://tauri.app/start/prerequisites/#linux) and `libudev-dev`.

```sh
cd app
cargo test                                   # core tests, no board needed
cargo run -p epaper-notetaker                # the app
npx @tauri-apps/cli@2 build                  # an installer
```

To release: set the same version in `app/Cargo.toml` and `firmware/CMakeLists.txt`, then push a tag
such as `v1.1.0`. GitHub builds the installers and the firmware, publishes the release and updates the
install page (once: *Settings → Pages → Source: GitHub Actions*).

## Firmware

Requires ESP-IDF v5.5.1.

```powershell
cd firmware
idf.py set-target esp32s3
idf.py -p COM15 build flash
```

The tests run without a board in the emulator (`firmware/test_app/emulator.sh`), and on one: `cd firmware/test_app && idf.py -p COM15 build flash`, then read the serial
output (`python tools/serial_read.py 20`).

## Earlier Python tools

The app does all of this. These remain for scripting and debugging.

### Laptop service

Requires Python 3.12 and the [Claude Code CLI](https://docs.claude.com/en/docs/claude-code)
logged in (used for the summaries).

```powershell
cd laptop
py -3.12 -m venv .venv
.venv\Scripts\pip install -e .[dev]
copy config.example.toml config.toml   # then edit notes_dir
.venv\Scripts\python -m pytest
.venv\Scripts\python -m notetaker process path\to\recording.opus
.venv\Scripts\python -m notetaker run              # watch <notes_dir>/audio
.venv\Scripts\python -m notetaker install-startup  # start with Windows
```

### Dashboard

```powershell
python tools\dashboard.py     # needs pyserial; opens http://localhost:8765
```

It shows whether the board is connected, its battery, and each recording as *ready to download*
or *downloaded*, with a download button and an audio player. It only listens on localhost. The
board is expected on `COM15` (change `PORT` in `tools/devctl.py`).

## Credits

- Waveform tables and the e-paper init sequence in `firmware/main/epd_luts.h` / `epd.c` are
  ported from Waveshare's ESP32-S3-ePaper-1.54 examples.
- Fonts are rendered from DejaVu Sans (Bitstream Vera license).
- Audio: `espressif/esp_codec_dev`, `espressif/esp_audio_codec`.
- Speech: [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) by NVIDIA
  (CC BY 4.0), converted to ONNX by the [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) project,
  which also runs it; [Whisper](https://github.com/openai/whisper) by OpenAI (MIT);
  [Silero VAD](https://github.com/snakers4/silero-vad) (MIT).
- Local summaries: [Ministral 3 3B](https://huggingface.co/mistralai/Ministral-3-3B-Instruct-2512-GGUF)
  by Mistral AI (Apache 2.0), run by [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT).
- App: [Tauri](https://tauri.app). Install page: [ESP Web Tools](https://esphome.github.io/esp-web-tools/).
- Earlier Python service: [faster-whisper](https://github.com/SYSTRAN/faster-whisper).

## License

MIT. See `LICENSE`. The Waveshare-derived parts and DejaVu-derived fonts keep their original terms.
