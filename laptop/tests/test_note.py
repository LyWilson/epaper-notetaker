from datetime import datetime
from pathlib import Path

from notetaker.models import RecordingMeta, Segment, Summary
from notetaker.note import is_effectively_empty, note_filename, render_note

META = RecordingMeta(Path("a.opus"), datetime(2026, 12, 14, 14, 2, 3), 4320.0)
SUM = Summary("Réunion budget", "Résumé ici.", ["Point A"], ["Paul: devis vendredi"])
SEGS = [Segment(65.4, 70.0, "Bonjour."), Segment(70.0, 72.0, "Hello.")]


def test_render_sections_in_order():
    md = render_note(META, SUM, SEGS)
    assert md.startswith("# Réunion budget — 2026-12-14 14:02 (1h12)")
    idx = [md.index(h) for h in ("## Résumé", "## Points clés", "## Actions à faire", "## Transcription complète")]
    assert idx == sorted(idx)
    assert "- Point A" in md and "- [ ] Paul: devis vendredi" in md


def test_duration_format():
    assert "(1h12)" in render_note(META, SUM, SEGS)
    m2 = RecordingMeta(META.audio_path, META.started_at, 754.0)
    assert "(12 min)" in render_note(m2, SUM, SEGS)


def test_transcript_timestamps():
    assert "[00:01:05] Bonjour." in render_note(META, SUM, SEGS)


def test_speaker_prefix():
    md = render_note(META, SUM, [Segment(0, 1, "Salut", speaker="Speaker 1")])
    assert "[00:00:00] Speaker 1: Salut" in md


def test_filename_basic():
    assert note_filename(META, "Réunion budget", lambda n: False) == "2026-12-14 14h02 - Réunion budget.md"


def test_filename_sanitized():
    name = note_filename(META, 'Budget: Q1/Q2? "été"', lambda n: False)
    assert name == "2026-12-14 14h02 - Budget Q1Q2 été.md"


def test_filename_long_and_empty():
    assert note_filename(META, "x" * 200, lambda n: False) == "2026-12-14 14h02 - " + "x" * 60 + ".md"
    assert note_filename(META, " ?? ", lambda n: False) == "2026-12-14 14h02 - Note.md"


def test_filename_collision():
    taken = {"2026-12-14 14h02 - A.md", "2026-12-14 14h02 - A (2).md"}
    assert note_filename(META, "A", lambda n: n in taken) == "2026-12-14 14h02 - A (3).md"


def test_empty_render():
    md = render_note(META, None, [])
    assert md.startswith("# Enregistrement sans parole")
    assert "Aucune parole détectée." in md


def test_is_effectively_empty():
    assert is_effectively_empty([Segment(0, 1, "euh oui bon")])
    assert not is_effectively_empty([Segment(0, 1, "mot " * 15)])
