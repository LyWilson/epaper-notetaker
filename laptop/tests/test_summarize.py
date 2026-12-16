import json
import subprocess
from datetime import datetime
from pathlib import Path

import pytest

import notetaker.summarize as sm
from notetaker.models import RecordingMeta, Segment, Summary

META = RecordingMeta(Path("20261214_140203.opus"), datetime(2026, 12, 14, 14, 2, 3), 600.0)
SEGS = [Segment(0.0, 3.0, "Bonjour, on parle du budget."), Segment(3.0, 6.0, "OK, let's decide.")]
GOOD = {"titre": "Réunion budget", "resume": "On a parlé du budget.",
        "points_cles": ["Budget"], "actions": ["Paul: envoyer le devis vendredi"]}


class Recorder:
    def __init__(self, stdout="", returncode=0):
        self.stdout, self.returncode, self.calls = stdout, returncode, []

    def __call__(self, argv, **kw):
        self.calls.append((argv, kw))
        return subprocess.CompletedProcess(argv, self.returncode, self.stdout, "boom")


def envelope(result: str) -> str:
    return json.dumps({"type": "result", "result": result})


def run_with(monkeypatch, stdout, code=0, segs=SEGS):
    rec = Recorder(stdout, code)
    monkeypatch.setattr(sm.subprocess, "run", rec)
    return rec, sm.summarize(segs, META, "opus")


def test_command_has_explicit_model(monkeypatch):
    rec, _ = run_with(monkeypatch, envelope(json.dumps(GOOD)))
    argv = rec.calls[0][0]
    assert argv[argv.index("--model") + 1] == "opus"
    assert argv[argv.index("--tools") + 1] == ""


def test_transcript_sent_via_stdin(monkeypatch):
    big = [Segment(float(i), float(i + 1), "x" * 100) for i in range(2000)]
    rec, _ = run_with(monkeypatch, envelope(json.dumps(GOOD)), segs=big)
    argv, kw = rec.calls[0]
    assert len(kw["input"]) >= 200_000
    assert all(len(a) < 8000 for a in argv)


def test_parses_result_json(monkeypatch):
    _, s = run_with(monkeypatch, envelope(json.dumps(GOOD)))
    assert s == Summary(**GOOD)


def test_parses_fenced_json(monkeypatch):
    _, s = run_with(monkeypatch, envelope("```json\n" + json.dumps(GOOD) + "\n```"))
    assert s.titre == "Réunion budget"


def test_nonzero_exit_raises(monkeypatch):
    with pytest.raises(sm.SummarizeError):
        run_with(monkeypatch, "", code=1)


def test_bad_json_raises(monkeypatch):
    with pytest.raises(sm.SummarizeError):
        run_with(monkeypatch, envelope("pas du json"))


def test_prompt_rules():
    p = sm.build_prompt(META)
    assert "français" in p
    assert "invente" in p.lower()
