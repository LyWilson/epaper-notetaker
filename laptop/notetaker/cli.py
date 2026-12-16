import argparse
import logging
import os
import sys
import time
from datetime import datetime
from pathlib import Path

LAPTOP_DIR = Path(__file__).resolve().parent.parent
DEFAULT_CONFIG = LAPTOP_DIR / "config.toml"


def _setup_logging(cfg, verbose: bool) -> None:
    handlers = [logging.FileHandler(cfg.state_dir / "notetaker.log", encoding="utf-8")]
    if verbose and sys.stderr:
        handlers.append(logging.StreamHandler())
    logging.basicConfig(level=logging.INFO, handlers=handlers,
                        format="%(asctime)s %(levelname)s %(message)s")


def cmd_process(cfg, args) -> int:
    from .jobs import process
    stage = process(Path(args.file), cfg, datetime.now())
    print(stage)
    return 0 if stage == "done" else 1


def cmd_run(cfg, args) -> int:
    from .jobs import due, process
    logging.getLogger("notetaker").info("loop started, inbox %s", cfg.inbox_dir)
    while True:
        try:
            for audio in due(cfg, datetime.now()):
                process(audio, cfg, datetime.now())
        except Exception:
            logging.getLogger("notetaker").exception("loop error")
        time.sleep(cfg.poll_seconds)


def cmd_install_startup(cfg, args) -> int:
    startup = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Startup"
    pythonw = LAPTOP_DIR / ".venv/Scripts/pythonw.exe"
    target = startup / "notetaker.cmd"
    target.write_text(
        f'@echo off\r\ncd /d "{LAPTOP_DIR}"\r\nstart "" "{pythonw}" -m notetaker run\r\n',
        encoding="utf-8")
    print(f"installed {target}")
    return 0


def main(argv=None) -> int:
    from .config import load_config
    ap = argparse.ArgumentParser(prog="notetaker")
    ap.add_argument("--config", default=str(DEFAULT_CONFIG))
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("process", help="process one audio file now")
    p.add_argument("file")
    sub.add_parser("run", help="watch the inbox forever")
    sub.add_parser("install-startup", help="start `run` at Windows sign-in")
    args = ap.parse_args(argv)
    cfg = load_config(Path(args.config))
    _setup_logging(cfg, verbose=args.cmd != "run" or sys.stderr is not None)
    return {"process": cmd_process, "run": cmd_run, "install-startup": cmd_install_startup}[args.cmd](cfg, args)
