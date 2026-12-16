"""On-disk job store and resumable stage runner. Audio files are only ever read."""
import json
import logging
import os
from dataclasses import asdict
from datetime import datetime, timedelta
from pathlib import Path

from .config import Config, meta_from_path
from .models import Segment, Summary
from .note import is_effectively_empty, note_filename, render_note
from .summarize import summarize
from .transcribe import transcribe

log = logging.getLogger("notetaker")

AUDIO_EXT = {".opus"}
MAX_ATTEMPTS = 5


def _write_atomic(path: Path, text: str) -> None:
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    os.replace(tmp, path)


def _job_path(cfg: Config, audio: Path) -> Path:
    return cfg.state_dir / f"{audio.stem}.json"


def load_job(cfg: Config, audio: Path) -> dict:
    p = _job_path(cfg, audio)
    if p.exists():
        return json.loads(p.read_text(encoding="utf-8"))
    return {"stage": "new", "attempts": 0, "last_error": None, "next_try": None, "note": None, "failed": False}


def _save_job(cfg: Config, audio: Path, job: dict) -> None:
    _write_atomic(_job_path(cfg, audio), json.dumps(job, ensure_ascii=False, indent=1))


def discover(cfg: Config) -> list[Path]:
    out = []
    for p in sorted(cfg.inbox_dir.iterdir()):
        if p.is_file() and p.suffix.lower() in AUDIO_EXT and not p.name.startswith("."):
            if load_job(cfg, p)["stage"] != "done":
                out.append(p)
    return out


def _is_due(job: dict, now: datetime) -> bool:
    return job["next_try"] is None or now >= datetime.fromisoformat(job["next_try"])


def due(cfg: Config, now: datetime) -> list[Path]:
    return [p for p in discover(cfg) if _is_due(load_job(cfg, p), now)]


def _save_segments(cfg: Config, audio: Path, segs: list[Segment], duration: float) -> None:
    data = {"duration": duration, "segments": [asdict(s) for s in segs]}
    _write_atomic(cfg.state_dir / f"{audio.stem}.segments.json", json.dumps(data, ensure_ascii=False))


def _load_segments(cfg: Config, audio: Path) -> tuple[list[Segment], float]:
    data = json.loads((cfg.state_dir / f"{audio.stem}.segments.json").read_text(encoding="utf-8"))
    return [Segment(**s) for s in data["segments"]], float(data["duration"])


def process(audio: Path, cfg: Config, now: datetime) -> str:
    job = load_job(cfg, audio)
    if job["stage"] == "done" or not _is_due(job, now):
        return job["stage"]
    try:
        if job["stage"] == "new":
            log.info("transcribing %s", audio.name)
            segs, dur = transcribe(audio, cfg.whisper_model, cfg.whisper_compute)
            _save_segments(cfg, audio, segs, dur)
            job.update(stage="transcribed", attempts=0, last_error=None, next_try=None, failed=False)
            _save_job(cfg, audio, job)

        segs, dur = _load_segments(cfg, audio)
        meta = meta_from_path(audio, dur)
        sum_path = cfg.state_dir / f"{audio.stem}.summary.json"

        if job["stage"] == "transcribed":
            if is_effectively_empty(segs):
                summary = None
            else:
                log.info("summarizing %s", audio.name)
                summary = summarize(segs, meta, cfg.claude_model)
            _write_atomic(sum_path, json.dumps(asdict(summary) if summary else None, ensure_ascii=False))
            job.update(stage="summarized", attempts=0, last_error=None, next_try=None, failed=False)
            _save_job(cfg, audio, job)

        if job["stage"] == "summarized":
            raw = json.loads(sum_path.read_text(encoding="utf-8"))
            summary = Summary(**raw) if raw else None
            titre = summary.titre if summary else "Enregistrement sans parole"
            name = note_filename(meta, titre, lambda n: (cfg.notes_dir / n).exists())
            _write_atomic(cfg.notes_dir / name, render_note(meta, summary, segs))
            job.update(stage="done", note=name, attempts=0, last_error=None, next_try=None, failed=False)
            _save_job(cfg, audio, job)
            log.info("note written: %s", name)
    except Exception as e:  # any stage failure: keep progress, retry later
        job["attempts"] += 1
        job["last_error"] = f"{type(e).__name__}: {e}"[:500]
        if job["attempts"] >= MAX_ATTEMPTS:
            job["failed"] = True
            delay = timedelta(days=1)
        else:
            delay = min(timedelta(minutes=10) * job["attempts"], timedelta(hours=6))
        job["next_try"] = (now + delay).isoformat()
        _save_job(cfg, audio, job)
        log.warning("%s failed at stage %s (attempt %d): %s", audio.name, job["stage"], job["attempts"], e)
    return job["stage"]
