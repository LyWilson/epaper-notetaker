import re
import tomllib
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path

from .models import RecordingMeta

_KEYS = {
    "notes_dir": str,
    "whisper_model": str,
    "whisper_compute": str,
    "claude_model": str,
    "poll_seconds": int,
}


@dataclass
class Config:
    notes_dir: Path
    whisper_model: str
    whisper_compute: str
    claude_model: str
    poll_seconds: int

    @property
    def inbox_dir(self) -> Path:
        return self.notes_dir / "audio"

    @property
    def state_dir(self) -> Path:
        return self.notes_dir / ".state"


def load_config(path: Path) -> Config:
    data = tomllib.loads(Path(path).read_text(encoding="utf-8"))
    for key, typ in _KEYS.items():
        if key not in data:
            raise ValueError(f"config {path}: missing key '{key}'")
        if not isinstance(data[key], typ):
            raise ValueError(f"config {path}: '{key}' must be {typ.__name__}")
    cfg = Config(
        notes_dir=Path(data["notes_dir"]).expanduser(),
        whisper_model=data["whisper_model"],
        whisper_compute=data["whisper_compute"],
        claude_model=data["claude_model"],
        poll_seconds=data["poll_seconds"],
    )
    cfg.inbox_dir.mkdir(parents=True, exist_ok=True)
    cfg.state_dir.mkdir(parents=True, exist_ok=True)
    return cfg


_NAME = re.compile(r"^(\d{8})_(\d{6})(?:_\d+)?$")


def meta_from_path(p: Path, duration_s: float) -> RecordingMeta:
    m = _NAME.match(p.stem)
    if m:
        started = datetime.strptime(m.group(1) + m.group(2), "%Y%m%d%H%M%S")
    else:
        started = datetime.fromtimestamp(p.stat().st_mtime).replace(microsecond=0)
    return RecordingMeta(audio_path=p, started_at=started, duration_s=duration_s)
