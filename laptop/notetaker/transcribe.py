"""Local speech-to-text with faster-whisper. Audio never leaves the laptop."""
import sys
from pathlib import Path

from faster_whisper import WhisperModel

from .models import Segment

_models: dict[tuple[str, str], "WhisperModel"] = {}


def _model(name: str, compute_type: str):
    key = (name, compute_type)
    if key not in _models:
        _models[key] = WhisperModel(name, device="cpu", compute_type=compute_type)
    return _models[key]


def transcribe(audio: Path, model_name: str, compute_type: str) -> tuple[list[Segment], float]:
    # No language= (auto) and multilingual=True: FR/EN switching is kept as spoken.
    segments, info = _model(model_name, compute_type).transcribe(
        str(audio), task="transcribe", multilingual=True, vad_filter=True, beam_size=5
    )
    out = [Segment(s.start, s.end, s.text.strip()) for s in segments]
    return out, float(info.duration)


def _ts(s: float) -> str:
    s = int(s)
    return f"{s // 3600:02d}:{s % 3600 // 60:02d}:{s % 60:02d}"


if __name__ == "__main__":
    import time
    path, model = Path(sys.argv[1]), (sys.argv[2] if len(sys.argv) > 2 else "large-v3-turbo")
    t0 = time.time()
    segs, dur = transcribe(path, model, "int8")
    sys.stdout.reconfigure(encoding="utf-8")
    for s in segs:
        print(f"[{_ts(s.start)}] {s.text}")
    print(f"--- audio {dur:.1f}s, wall {time.time() - t0:.1f}s, model {model}", file=sys.stderr)
