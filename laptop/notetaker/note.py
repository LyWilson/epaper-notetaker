"""Markdown note rendering and Windows-safe filenames."""
import re
from typing import Callable

from .models import RecordingMeta, Segment, Summary
from .summarize import transcript_text

_BAD = re.compile(r'[<>:"/\\|?*\x00-\x1f]')


def _duration(seconds: float) -> str:
    m = int(seconds // 60)
    return f"{m // 60}h{m % 60:02d}" if m >= 60 else f"{m} min"


def note_filename(meta: RecordingMeta, titre: str, existing: Callable[[str], bool]) -> str:
    clean = " ".join(_BAD.sub("", titre).split())[:60].strip().rstrip(".") or "Note"
    base = f"{meta.started_at:%Y-%m-%d %Hh%M} - {clean}"
    name, n = f"{base}.md", 2
    while existing(name):
        name, n = f"{base} ({n}).md", n + 1
    return name


def is_effectively_empty(segments: list[Segment]) -> bool:
    return sum(len(s.text.split()) for s in segments) < 15


def render_note(meta: RecordingMeta, summary: Summary | None, segments: list[Segment]) -> str:
    titre = summary.titre if summary else "Enregistrement sans parole"
    out = [f"# {titre} — {meta.started_at:%Y-%m-%d %H:%M} ({_duration(meta.duration_s)})", ""]
    out += ["## Résumé", "", summary.resume if summary else "Aucune parole détectée.", ""]
    out += ["## Points clés", ""] + [f"- {p}" for p in (summary.points_cles if summary else [])] + [""]
    out += ["## Actions à faire", ""] + [f"- [ ] {a}" for a in (summary.actions if summary else [])] + [""]
    out += ["## Transcription complète", "", transcript_text(segments), ""]
    out += [f"<sub>Audio : {meta.audio_path.name}</sub>", ""]
    return "\n".join(out)
