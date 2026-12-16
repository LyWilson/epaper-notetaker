from types import SimpleNamespace

import pytest

import notetaker.transcribe as tr
from notetaker.models import Segment


class FakeModel:
    calls = []

    def __init__(self, name, device, compute_type):
        self.args = (name, device, compute_type)

    def transcribe(self, path, **kw):
        FakeModel.calls.append(kw)
        segs = iter([
            SimpleNamespace(start=0.0, end=2.5, text="  Bonjour à tous. "),
            SimpleNamespace(start=2.5, end=5.0, text=" Let's start the meeting."),
        ])
        return segs, SimpleNamespace(duration=61.5)


@pytest.fixture(autouse=True)
def fake(monkeypatch):
    FakeModel.calls.clear()
    tr._models.clear()
    monkeypatch.setattr(tr, "WhisperModel", FakeModel)


def test_maps_segments(tmp_path):
    segs, _ = tr.transcribe(tmp_path / "a.opus", "large-v3-turbo", "int8")
    assert segs == [
        Segment(0.0, 2.5, "Bonjour à tous."),
        Segment(2.5, 5.0, "Let's start the meeting."),
    ]


def test_never_translates(tmp_path):
    tr.transcribe(tmp_path / "a.opus", "large-v3-turbo", "int8")
    kw = FakeModel.calls[0]
    assert kw["task"] == "transcribe"
    assert kw["multilingual"] is True
    assert "language" not in kw


def test_returns_duration(tmp_path):
    _, dur = tr.transcribe(tmp_path / "a.opus", "large-v3-turbo", "int8")
    assert dur == 61.5


def test_model_cached(tmp_path):
    tr.transcribe(tmp_path / "a.opus", "m", "int8")
    tr.transcribe(tmp_path / "b.opus", "m", "int8")
    assert len(tr._models) == 1
