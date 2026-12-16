from dataclasses import dataclass, field
from datetime import datetime
from pathlib import Path


@dataclass
class Segment:
    start: float
    end: float
    text: str
    speaker: str | None = None  # reserved for future diarization


@dataclass
class Summary:
    titre: str
    resume: str
    points_cles: list[str] = field(default_factory=list)
    actions: list[str] = field(default_factory=list)


@dataclass
class RecordingMeta:
    audio_path: Path
    started_at: datetime
    duration_s: float
