import os
from datetime import datetime
from pathlib import Path

import pytest

from notetaker.config import load_config, meta_from_path


def write_cfg(tmp_path, notes_dir, drop=None):
    vals = {
        "notes_dir": f'"{notes_dir.as_posix()}"',
        "whisper_model": '"large-v3-turbo"',
        "whisper_compute": '"int8"',
        "claude_model": '"opus"',
        "poll_seconds": "30",
    }
    if drop:
        vals.pop(drop)
    p = tmp_path / "config.toml"
    p.write_text("\n".join(f"{k} = {v}" for k, v in vals.items()), encoding="utf-8")
    return p


def test_load_defaults(tmp_path):
    notes = tmp_path / "Notes vocales"
    cfg = load_config(write_cfg(tmp_path, notes))
    assert cfg.notes_dir == notes
    assert cfg.whisper_model == "large-v3-turbo"
    assert cfg.whisper_compute == "int8"
    assert cfg.claude_model == "opus"
    assert cfg.poll_seconds == 30
    assert cfg.inbox_dir == notes / "audio" and cfg.inbox_dir.is_dir()
    assert cfg.state_dir == notes / ".state" and cfg.state_dir.is_dir()


def test_missing_key_errors(tmp_path):
    with pytest.raises(ValueError, match="claude_model"):
        load_config(write_cfg(tmp_path, tmp_path / "n", drop="claude_model"))


def test_meta_from_filename(tmp_path):
    m = meta_from_path(tmp_path / "20261214_140203.opus", 61.0)
    assert m.started_at == datetime(2026, 12, 14, 14, 2, 3)
    assert m.duration_s == 61.0


def test_meta_collision_suffix(tmp_path):
    m = meta_from_path(tmp_path / "20261214_140203_2.opus", 1.0)
    assert m.started_at == datetime(2026, 12, 14, 14, 2, 3)


def test_meta_bad_name_uses_mtime(tmp_path):
    p = tmp_path / "phone recording.opus"
    p.write_bytes(b"x")
    ts = datetime(2025, 5, 6, 7, 8, 9).timestamp()
    os.utime(p, (ts, ts))
    assert meta_from_path(p, 1.0).started_at == datetime(2025, 5, 6, 7, 8, 9)


def test_notes_dir_expands_home(tmp_path, monkeypatch):
    monkeypatch.setenv("USERPROFILE", str(tmp_path))
    monkeypatch.setenv("HOME", str(tmp_path))
    p = tmp_path / "config.toml"
    p.write_text('notes_dir = "~/Notes vocales"\nwhisper_model = "large-v3-turbo"\n'
                 'whisper_compute = "int8"\nclaude_model = "opus"\npoll_seconds = 30\n', encoding="utf-8")
    cfg = load_config(p)
    assert cfg.notes_dir == tmp_path / "Notes vocales"
    assert (tmp_path / "Notes vocales" / "audio").is_dir()
