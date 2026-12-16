import json
import os
from datetime import datetime, timedelta
from pathlib import Path

import pytest

import notetaker.jobs as jobs
from notetaker.config import Config
from notetaker.models import Segment, Summary
from notetaker.summarize import SummarizeError

NOW = datetime(2026, 12, 14, 16, 0, 0)
WORDS = [Segment(0.0, 5.0, "on parle du budget " * 5)]


@pytest.fixture
def cfg(tmp_path):
    c = Config(tmp_path / "Notes", "m", "int8", "opus", 30)
    c.inbox_dir.mkdir(parents=True)
    c.state_dir.mkdir(parents=True)
    return c


@pytest.fixture
def calls(monkeypatch):
    log = {"transcribe": 0, "summarize": 0}

    def fake_tr(audio, model, compute):
        log["transcribe"] += 1
        return log.get("segs", WORDS), 754.0

    def fake_sum(segs, meta, model):
        log["summarize"] += 1
        if log.get("fail"):
            raise SummarizeError("offline")
        return Summary("Réunion budget", "Résumé.", ["A"], [])

    monkeypatch.setattr(jobs, "transcribe", fake_tr)
    monkeypatch.setattr(jobs, "summarize", fake_sum)
    return log


def drop(cfg, name="20261214_140203.opus"):
    p = cfg.inbox_dir / name
    p.write_bytes(b"OggS fake audio")
    return p


def test_full_run_writes_note(cfg, calls):
    a = drop(cfg)
    assert jobs.process(a, cfg, NOW) == "done"
    note = cfg.notes_dir / "2026-12-14 14h02 - Réunion budget.md"
    assert note.exists() and "## Résumé" in note.read_text(encoding="utf-8")
    assert jobs.discover(cfg) == []


def test_resume_after_crash(cfg, calls):
    a = drop(cfg)
    st = cfg.state_dir
    (st / f"{a.stem}.segments.json").write_text(json.dumps(
        {"duration": 754.0, "segments": [{"start": 0.0, "end": 5.0, "text": "on parle du budget " * 5, "speaker": None}]}),
        encoding="utf-8")
    (st / f"{a.stem}.json").write_text(json.dumps(
        {"stage": "transcribed", "attempts": 0, "last_error": None, "next_try": None, "note": None, "failed": False}),
        encoding="utf-8")
    assert jobs.process(a, cfg, NOW) == "done"
    assert calls["transcribe"] == 0 and calls["summarize"] == 1


def test_claude_failure_retried_later(cfg, calls):
    a = drop(cfg)
    calls["fail"] = True
    assert jobs.process(a, cfg, NOW) == "transcribed"
    job = jobs.load_job(cfg, a)
    assert job["attempts"] == 1 and "offline" in job["last_error"]
    assert job["next_try"] == (NOW + timedelta(minutes=10)).isoformat()
    assert jobs.due(cfg, NOW + timedelta(minutes=5)) == []
    assert jobs.due(cfg, NOW + timedelta(minutes=11)) == [a]
    calls["fail"] = False
    assert jobs.process(a, cfg, NOW + timedelta(minutes=11)) == "done"
    assert calls["transcribe"] == 1


def test_gives_up_to_daily_after_5(cfg, calls):
    a = drop(cfg)
    calls["fail"] = True
    t = NOW
    for _ in range(5):
        jobs.process(a, cfg, t)
        t = datetime.fromisoformat(jobs.load_job(cfg, a)["next_try"])
    job = jobs.load_job(cfg, a)
    assert job["failed"] is True and job["stage"] == "transcribed"
    assert t - NOW > timedelta(hours=23)


def test_empty_transcript_skips_claude(cfg, calls):
    a = drop(cfg)
    calls["segs"] = [Segment(0.0, 1.0, "euh oui bon")]
    assert jobs.process(a, cfg, NOW) == "done"
    assert calls["summarize"] == 0
    notes = list(cfg.notes_dir.glob("*.md"))
    assert len(notes) == 1 and "Aucune parole détectée." in notes[0].read_text(encoding="utf-8")


def test_part_files_ignored(cfg, calls):
    (cfg.inbox_dir / "20261214_150000.opus.part").write_bytes(b"x")
    (cfg.inbox_dir / ".hidden.opus").write_bytes(b"x")
    a = drop(cfg)
    assert jobs.discover(cfg) == [a]


def test_audio_untouched(cfg, calls):
    a = drop(cfg)
    before = (a.read_bytes(), os.stat(a).st_mtime_ns)
    jobs.process(a, cfg, NOW)
    assert (a.read_bytes(), os.stat(a).st_mtime_ns) == before
