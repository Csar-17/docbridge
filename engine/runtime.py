"""Un trabajo por proceso. El canal de eventos es independiente de los logs de terceros."""
import json
import os
from pathlib import Path
import tempfile

_sink = None
_source = ""
_last = -1


def start(stream, source):
    global _sink, _source, _last
    _sink, _source, _last = stream, str(source), -1


def emit(kind, **data):
    if _sink:
        print(json.dumps(dict(type=kind, **data), ensure_ascii=False), file=_sink, flush=True)


def progress(current, total, message, source=None):
    global _last
    scratch = os.environ.get("DOCBRIDGE_SCRATCH")
    if scratch and (Path(scratch) / "cancel").exists():
        raise InterruptedError("Trabajo cancelado.")
    percent = min(99, int(100 * current / max(total, 1)))
    if percent > _last:
        emit("Progress", percent=percent, current_file=str(source or _source), message=message)
        _last = percent


def warning(message):
    emit("Warning", message=message)


def publish(staged, folder):
    """Publicación atómica sin sustitución, incluso entre dos instancias."""
    for index in range(1, 100000):
        suffix = "" if index == 1 else f"_{index}"
        dest = folder / f"{staged.stem}{suffix}{staged.suffix}"
        try:
            if os.name == "nt":
                staged.rename(dest)
            else:
                os.link(staged, dest)
            return dest
        except FileExistsError:
            continue
    raise FileExistsError("No quedan nombres de salida disponibles.")


def stage(folder):
    folder.mkdir(parents=True, exist_ok=True)
    return tempfile.TemporaryDirectory(prefix=".tmp_docbridge_", dir=os.getenv("DOCBRIDGE_SCRATCH") or folder)
