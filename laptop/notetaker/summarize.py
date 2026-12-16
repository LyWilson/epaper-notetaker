"""French summary via Claude Code headless (`claude -p`). Transcript goes on stdin."""
import json
import re
import shutil
import subprocess

from .models import RecordingMeta, Segment, Summary


class SummarizeError(Exception):
    pass


def _ts(s: float) -> str:
    s = int(s)
    return f"{s // 3600:02d}:{s % 3600 // 60:02d}:{s % 60:02d}"


def transcript_text(segments: list[Segment]) -> str:
    lines = []
    for s in segments:
        who = f"{s.speaker}: " if s.speaker else ""
        lines.append(f"[{_ts(s.start)}] {who}{s.text}")
    return "\n".join(lines)


def build_prompt(meta: RecordingMeta) -> str:
    when = meta.started_at.strftime("%d/%m/%Y %H:%M")
    return (
        f"Tu reçois sur l'entrée standard la transcription d'un enregistrement du {when} "
        "(conversation ou réunion, en français et/ou en anglais, horodatée).\n"
        "Règles strictes :\n"
        "- Réponds uniquement en français, même si la conversation est en anglais.\n"
        "- Utilise seulement les informations présentes dans la transcription. "
        "N'invente jamais de noms, de dates, de chiffres ou de décisions. "
        "Si une information manque, ne la devine pas.\n"
        "- Réponds uniquement avec un objet JSON, sans texte autour, de la forme :\n"
        '{"titre": "titre court (60 caractères max)", '
        '"resume": "un paragraphe : de quoi il était question et ce qui a été décidé", '
        '"points_cles": ["..."], '
        '"actions": ["qui / quoi / quand si mentionné"]}\n'
        "- \"actions\" vaut [] s'il n'y a aucune action."
    )


def _claude() -> str:
    return shutil.which("claude") or "claude"


def _parse(stdout: str) -> Summary:
    try:
        result = json.loads(stdout)["result"]
        m = re.search(r"\{.*\}", result, re.S)  # tolerates ```json fences / stray text
        obj = json.loads(m.group(0) if m else result)
        return Summary(
            titre=str(obj["titre"]).strip(),
            resume=str(obj["resume"]).strip(),
            points_cles=[str(x) for x in obj.get("points_cles", [])],
            actions=[str(x) for x in obj.get("actions", [])],
        )
    except (ValueError, KeyError, TypeError, AttributeError) as e:
        raise SummarizeError(f"unparseable Claude output: {e}: {stdout[:300]!r}") from e


def summarize(segments: list[Segment], meta: RecordingMeta, model: str, timeout_s: int = 900) -> Summary:
    argv = [
        _claude(), "-p", build_prompt(meta),
        "--model", model,
        "--output-format", "json",
        "--tools", "",
        "--no-session-persistence",
        "--strict-mcp-config",
    ]
    try:
        cp = subprocess.run(argv, input=transcript_text(segments), capture_output=True,
                            text=True, encoding="utf-8", timeout=timeout_s)
    except (subprocess.TimeoutExpired, OSError) as e:
        raise SummarizeError(f"claude failed to run: {e}") from e
    if cp.returncode != 0:
        raise SummarizeError(f"claude exit {cp.returncode}: {(cp.stderr or cp.stdout)[:300]}")
    return _parse(cp.stdout)
