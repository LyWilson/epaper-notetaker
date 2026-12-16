<p align="center"><img src="tools/assets/dashboard_preview.png" width="128" alt="icon"></p>

# E-paper voice note taker

Turns a **Waveshare ESP32-S3-ePaper-1.54** board into a pocket voice recorder, and turns the
recordings into French Markdown notes on a Windows laptop: summary, key points, action items
and the full transcript. Speech can switch between French and English.

- Press **BOOT** to start recording, press again to stop. The e-paper screen shows the state
  (`PRÊT`, `REC 0:12`, errors, battery, files still to send).
- Hold **PWR** 2 s to switch off (screen shows `Éteint`).
- Audio is saved on the SD card as Ogg Opus (16 kHz mono, 20 kbps, about 9 MB per hour).
- On the laptop, **faster-whisper** transcribes locally (no cloud speech-to-text) and
  **Claude** (`claude -p`) writes the note.

> **Version 1.0.1.** Files move from the board to the laptop over USB (the local dashboard).
> Bluetooth transfer, deep sleep and wake-to-record are planned next
> (see `docs/specs/2026-12-14-voice-notetaker-design.md`).

## Repository layout

| Path | What |
|---|---|
| `firmware/` | ESP-IDF 5.5 firmware: recorder, Ogg Opus writer, e-paper UI, button/power handling |
| `firmware/test_app/` | Unity tests that run on the board (Ogg pages, file names, UI state machine) |
| `laptop/` | Python service: transcription, summary, note writing, resumable job queue |
| `tools/dashboard.py` | Local web page: board connection, battery, recordings, download over USB |
| `tools/devctl.py` | Command-line access to the board's USB console (list, get, set clock, test recordings) |
| `tools/gen_font.py`, `tools/make_icon.py` | Generate the bitmap fonts and the dashboard icon |
| `tools/findings.md` | Hardware notes: pin map, mic levels, measurements |
| `docs/` | Design and implementation plans |

## Firmware

Requires ESP-IDF v5.5.1.

```powershell
cd firmware
idf.py set-target esp32s3
idf.py -p COM15 build flash
```

On-board tests: `cd firmware/test_app && idf.py -p COM15 build flash`, then read the serial
output (`python tools/serial_read.py 20`).

## Laptop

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

## Dashboard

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
- Transcription: [faster-whisper](https://github.com/SYSTRAN/faster-whisper).

## License

MIT. See `LICENSE`. The Waveshare-derived parts and DejaVu-derived fonts keep their original terms.
