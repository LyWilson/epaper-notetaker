# Plan 2 — Laptop pipeline: audio → transcript → French note

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Any `.opus` recording dropped into the inbox folder becomes a Markdown note (French summary, key points, actions, full FR/EN transcript) within ~2 h for a 2 h recording, resumably and without ever deleting audio.

**Architecture:** A Python package `notetaker` in `laptop/`. Pipeline stages (transcribe → [future diarize] → summarize → write note) are separate modules; a job store persists each recording's progress on disk so work resumes after a shutdown. A `run` loop polls the inbox. Plan 3's BLE receiver only has to drop finished files into the inbox. Independent of the board: testable today with any audio file.

**Tech Stack:** Python 3.12, `faster-whisper`, Claude Code CLI (`claude -p`), `ffprobe` (ffmpeg), `pytest`, stdlib `tomllib`, `subprocess`, `json`.

**Spec:** `<repo>\docs\specs\2026-12-14-voice-notetaker-design.md` (read §7.3, §9).

## Global Constraints

- Not a git repo; owner does not want commits: **no commit steps**.
- **Transcription is local only.** Audio never leaves the laptop. Only transcript text goes to Claude.
- **Audio is never deleted or modified** by the pipeline.
- Turnaround: note ready **≤ 2 h** after a **2 h** recording lands in the inbox.
- Summary **in French**, only facts present in the transcript. Transcript kept **as spoken** (FR/EN), not translated.
- Claude via `claude -p` with the owner's existing login, **model set explicitly** from config (default `opus`), never the CLI default.
- Note filename: `YYYY-MM-DD HHhMM - <titre court>.md`. Note sections exactly: `## Résumé`, `## Points clés`, `## Actions à faire`, `## Transcription complète`.
- Default notes folder: `~\Documents\Notes vocales` (owner may change in config); audio inbox `<notes>\audio\`; internal state `<notes>\.state\`.
- Pipeline must allow inserting a diarization stage between transcribe and summarize without changing other stages (stages pass a `list[Segment]`; a future `Segment.speaker` field defaults to `None`).

## Review Focus

1. **2 h transcript passed to Claude** → must go through **stdin**, not command-line arguments (Windows limits a command line to ~32 k characters). (Task 3 `test_transcript_sent_via_stdin`.)
2. **Silent or near-empty recording** (button pressed by accident) → note written saying `Aucune parole détectée`, Claude not called, so nothing gets invented. (Task 4 `test_empty_transcript_skips_claude`.)
3. **Claude title contains characters Windows forbids** (`: / ? "` etc.) or accents → valid filename, accents kept, no overwrite of an existing note. (Task 4 `test_filename_sanitized`, `test_filename_collision`.)
4. **Laptop shut down mid-transcription, or Claude CLI not logged in / offline** → job resumes on next start from the last finished stage; failures logged and retried, audio untouched. (Task 5 `test_resume_after_crash`, `test_claude_failure_retried_later`.)
5. **File still being written into the inbox** (Plan 3 writes `*.part` then renames) → never picked up half-written. (Task 5 `test_part_files_ignored`.)

---

## File structure

```
laptop/
  pyproject.toml          deps + console script `notetaker`
  config.toml             notes_dir, whisper_model, whisper_compute, claude_model, poll_seconds
  notetaker/
    __init__.py
    config.py             load + validate config
    models.py             Segment, Summary, RecordingMeta dataclasses
    transcribe.py         faster-whisper wrapper
    summarize.py          claude -p wrapper + prompt
    note.py               Markdown rendering + filename
    jobs.py               on-disk job store + stage runner
    cli.py                `notetaker process <file>`, `notetaker run`, `notetaker install-startup`
    __main__.py
  tests/
    test_config.py test_note.py test_summarize.py test_jobs.py test_transcribe.py
    fixtures/             tiny audio clip(s)
```

---

### Task 1: Project, config, data models

**Files:**
- Create: `laptop/pyproject.toml`, `laptop/config.toml`, `notetaker/__init__.py`, `config.py`, `models.py`, `tests/test_config.py`

**Interfaces:**
- Produces:
  - `@dataclass Segment: start: float; end: float; text: str; speaker: str | None = None`
  - `@dataclass Summary: titre: str; resume: str; points_cles: list[str]; actions: list[str]`
  - `@dataclass RecordingMeta: audio_path: Path; started_at: datetime; duration_s: float`
  - `@dataclass Config: notes_dir: Path; whisper_model: str; whisper_compute: str; claude_model: str; poll_seconds: int` with properties `inbox_dir` (`notes_dir/"audio"`) and `state_dir` (`notes_dir/".state"`).
  - `def load_config(path: Path) -> Config` — creates `inbox_dir` and `state_dir` if missing.
  - `def meta_from_path(p: Path, duration_s: float) -> RecordingMeta` — parses `YYYYMMDD_HHMMSS[_N].opus`; unparseable name → file mtime.
- Defaults in `config.toml`: `notes_dir = "~/Documents/Notes vocales"`, `whisper_model = "large-v3-turbo"`, `whisper_compute = "int8"`, `claude_model = "opus"`, `poll_seconds = 30`.

- [ ] **Step 1:** Write failing tests: `test_load_defaults` (all five values, dirs created under a tmp notes_dir), `test_missing_key_errors` (clear `ValueError` naming the key), `test_meta_from_filename` (`20261214_140203.opus` → 2026-12-14 14:02:03), `test_meta_collision_suffix` (`20261214_140203_2.opus` parses the same time), `test_meta_bad_name_uses_mtime`.
- [ ] **Step 2:** `cd laptop && python -m pytest tests/test_config.py -v` → FAIL.
- [ ] **Step 3:** Install deps (`python -m pip install -e .[dev]`; ffmpeg via `winget install Gyan.FFmpeg`), implement.
- [ ] **Step 4:** Tests PASS.

### Task 2: Transcription (faster-whisper, FR/EN)

**Files:**
- Create: `notetaker/transcribe.py`, `tests/test_transcribe.py`, `tests/fixtures/`

**Interfaces:**
- Produces: `def transcribe(audio: Path, model_name: str, compute_type: str) -> tuple[list[Segment], float]` returning segments and audio duration in seconds. Calls `WhisperModel(model_name, device="cpu", compute_type=compute_type).transcribe(str(audio), task="transcribe", multilingual=True, vad_filter=True, beam_size=5)`; model instance cached per (name, compute). Never passes `language=` (auto) and never `task="translate"`.

- [ ] **Step 1:** Failing unit tests with `WhisperModel` monkeypatched: `test_maps_segments` (start/end/text stripped), `test_never_translates` (asserts kwargs `task=="transcribe"`, `multilingual is True`, no `language`), `test_returns_duration` (from `info.duration`).
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS.
- [ ] **Step 5: Real mixed-language check (owner audio):** use the Task 2 (Plan 1) mixed FR/EN mic recording, or have the owner record one on the laptop mic. Run `python -m notetaker.transcribe <file>` (add a `__main__` block printing `[hh:mm:ss] text`). Pass = French parts in French, English parts in English (not translated), words mostly right. If English gets translated to French or vice versa, try `large-v3`, then report to the owner before continuing.
- [ ] **Step 6: Speed benchmark:** transcribe a 10-min clip with `large-v3-turbo` int8, then with `large-v3` int8. Record wall time in `laptop/BENCHMARK.md`. Choose the most accurate model whose time × 12 ≤ 100 min (leaves margin under 2 h for a 2 h meeting). Set it in `config.toml`.

### Task 3: Summary with Claude (`claude -p`)

**Files:**
- Create: `notetaker/summarize.py`, `tests/test_summarize.py`

**Interfaces:**
- Consumes: `Segment`, `Summary`, `RecordingMeta`, `Config.claude_model`.
- Produces:
  - `def build_prompt(meta: RecordingMeta) -> str` — instructions only (transcript is sent separately on stdin).
  - `def summarize(segments: list[Segment], meta: RecordingMeta, model: str, timeout_s: int = 900) -> Summary`
  - Raises `SummarizeError(str)` on non-zero exit, timeout, or unparseable output.
- Invocation: `subprocess.run(["claude", "-p", build_prompt(meta), "--model", model, "--output-format", "json"], input=<transcript text>, capture_output=True, text=True, encoding="utf-8", timeout=timeout_s)` with tools disabled (use the CLI's current flag for disabling tools — check `claude --help`). Transcript text on stdin as `[hh:mm:ss] text` lines. Parse the CLI's JSON envelope, take its `result` string, parse that as the JSON object below (tolerate a ```json fence).
- Prompt requirements (exact content is the builder's wording; these rules are fixed): answer **only in French** even if the conversation is in English; use **only** information present in the transcript, never invent names, dates or decisions; return **only** a JSON object `{"titre": str (≤ 60 chars), "resume": str (one paragraph), "points_cles": [str], "actions": [str]}` where each action says who/what/when if mentioned, `[]` if none.

- [ ] **Step 1:** Failing tests with `subprocess.run` monkeypatched:
  - `test_command_has_explicit_model`: argv contains `--model` followed by the configured model.
  - `test_transcript_sent_via_stdin`: a 200 000-character transcript is passed in `input=`, and no argv element exceeds 8 000 characters.
  - `test_parses_result_json`: envelope `{"result": "{\"titre\":\"Réunion budget\",...}"}` → `Summary(titre="Réunion budget", ...)`.
  - `test_parses_fenced_json`: result wrapped in ```json fences parses.
  - `test_nonzero_exit_raises`, `test_bad_json_raises` → `SummarizeError`.
  - `test_prompt_rules`: `build_prompt` text contains `français` and an instruction not to invent information.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS.
- [ ] **Step 5: Live check:** summarize the Task 2 transcript for real. Pass = valid JSON, French, nothing in it absent from the transcript (owner reads both).

### Task 4: Note rendering and filename

**Files:**
- Create: `notetaker/note.py`, `tests/test_note.py`

**Interfaces:**
- Produces:
  - `def note_filename(meta: RecordingMeta, titre: str, existing: Callable[[str], bool]) -> str` → `2026-12-14 14h02 - Réunion budget.md`; strips `<>:"/\|?*` and control chars, collapses spaces, title cut to 60 chars, empty title → `Note`; if taken, ` (2)`, ` (3)`…
  - `def render_note(meta: RecordingMeta, summary: Summary | None, segments: list[Segment]) -> str` — header `# <titre> — 2026-12-14 14:02 (1h12)`, then the four sections from Global Constraints; transcript lines `[hh:mm:ss] text` (prefix `Speaker:` when `segment.speaker` is set). `summary=None` → title `Enregistrement sans parole`, `## Résumé` body `Aucune parole détectée.`, other sections empty.
  - `def is_effectively_empty(segments: list[Segment]) -> bool` — fewer than 15 words total.

- [ ] **Step 1:** Failing tests: `test_render_sections_in_order`, `test_duration_format` (4320 s → `1h12`; 754 s → `12 min`), `test_transcript_timestamps` (65.4 s → `[00:01:05]`), `test_filename_sanitized` (`Budget: Q1/Q2?` → `... - Budget Q1Q2.md`, accents kept), `test_filename_collision`, `test_empty_render` (summary None → `Aucune parole détectée.`), `test_empty_transcript_skips_claude` lives in Task 5 (needs the runner).
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS.

### Task 5: Job store, resumable runner, CLI

**Files:**
- Create: `notetaker/jobs.py`, `notetaker/cli.py`, `notetaker/__main__.py`, `tests/test_jobs.py`

**Interfaces:**
- Consumes: `transcribe`, `summarize`, `render_note`, `note_filename`, `is_effectively_empty`, `load_config`.
- Produces:
  - Job state file `<state_dir>/<audio stem>.json`: `{"stage": "new"|"transcribed"|"summarized"|"done"|"failed", "attempts": int, "last_error": str|null, "next_try": iso-datetime|null, "note": str|null}`; stage outputs `<stem>.segments.json`, `<stem>.summary.json` alongside. Writes are atomic (write temp + `os.replace`).
  - `def discover(cfg: Config) -> list[Path]` — `*.opus` in inbox without a `done` job; ignores `*.part` and hidden files.
  - `def process(audio: Path, cfg: Config, now: datetime) -> str` — runs remaining stages from the saved stage; returns final stage. Empty transcript → write empty note, skip Claude. Stage failure → `attempts += 1`, `last_error`, `next_try = now + 10 min × attempts` (max 6 h); after 5 attempts stage `failed` (still retried once a day). Audio file is only ever read.
  - CLI: `notetaker process <file>` (one file, verbose), `notetaker run` (loop: `discover` → `process` each due job, sleep `poll_seconds`; logs to `<state_dir>/notetaker.log`), `notetaker install-startup` (writes `notetaker.cmd` into `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup` that runs `pythonw -m notetaker run` from `laptop/`).

- [ ] **Step 1:** Failing tests (stages monkeypatched):
  - `test_full_run_writes_note`: new file → `done`, note file exists in `notes_dir` with expected name.
  - `test_resume_after_crash`: job saved at `transcribed` with segments file → `process` does not call `transcribe` again, calls `summarize` once.
  - `test_claude_failure_retried_later`: `summarize` raises → stage stays `transcribed`, `attempts == 1`, `next_try` = now + 10 min; `discover`+due check skips it before then.
  - `test_empty_transcript_skips_claude`: transcript of 3 words → `summarize` never called, note contains `Aucune parole détectée.`
  - `test_part_files_ignored`: `x.opus.part` in inbox → not discovered.
  - `test_audio_untouched`: file bytes and mtime unchanged after `process`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Full suite `python -m pytest -v` → all PASS.
- [ ] **Step 5: End-to-end:** copy a real recording (from Plan 1 Task 4, or any phone recording converted with `ffmpeg -i in.m4a -c:a libopus -b:a 20k 20261214_140203.opus`) into the inbox, run `notetaker run`. Expected: note appears in `Documents\Notes vocales` with all four sections, French summary; log shows timings. Kill the process during transcription, restart → it resumes and finishes.
- [ ] **Step 6:** `notetaker install-startup`, sign out/in → `notetaker.log` shows the loop started.

---

**Done when:** the full test suite passes, the mixed FR/EN live check passes, the benchmark shows a 2 h recording fits in ≤ 2 h, and an end-to-end note lands in the notes folder.
