import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

EXT_WORD = {".docx", ".doc", ".rtf", ".odt"}
EXT_PPT = {".pptx", ".ppt", ".odp"}
EXT_EXCEL = {".xlsx", ".xls", ".ods"}
EXT_SOPORTADAS = EXT_WORD | EXT_PPT | EXT_EXCEL


def buscar_libreoffice() -> str | None:
    en_path = shutil.which("soffice") or shutil.which("libreoffice")
    if en_path:
        return en_path
    candidatos = [
        Path(r"C:\Program Files\LibreOffice\program\soffice.exe"),
        Path(r"C:\Program Files (x86)\LibreOffice\program\soffice.exe"),
    ]
    for ruta in candidatos:
        if ruta.is_file():
            return str(ruta)
    return None


def detectar_motores() -> dict[str, object]:
    tiene_pywin32 = False
    office_apps: dict[str, bool] = {"word": False, "powerpoint": False, "excel": False}
    try:
        import winreg

        for clave, prog_id in (
            ("word", "Word.Application"),
            ("powerpoint", "PowerPoint.Application"),
            ("excel", "Excel.Application"),
        ):
            try:
                with winreg.OpenKey(winreg.HKEY_CLASSES_ROOT, prog_id):
                    office_apps[clave] = True
            except OSError:
                pass
    except Exception:
        pass

    try:
        import win32com.client  # noqa: F401
        import pythoncom  # noqa: F401

        tiene_pywin32 = True
    except (ImportError, OSError):
        tiene_pywin32 = False

    soffice = buscar_libreoffice()
    return {
        "pywin32": tiene_pywin32,
        "office_com": office_apps,
        "office_disponible": tiene_pywin32 and any(office_apps.values()),
        "libreoffice": soffice,
        "libreoffice_disponible": soffice is not None,
    }


def _convertir_con_office_com(entrada: Path, salida: Path) -> str:
    import pythoncom
    import win32com.client
    import win32process

    ext = entrada.suffix.lower()
    in_str = str(entrada.resolve())
    out_str = str(salida.resolve())
    salida.parent.mkdir(parents=True, exist_ok=True)

    pythoncom.CoInitialize()
    app = None
    doc = None
    guard = None
    previous = set(win32process.EnumProcesses())
    try:
        if ext in EXT_WORD:
            app = win32com.client.DispatchEx("Word.Application")
            app.Visible = False
            app.DisplayAlerts = 0
            app.AutomationSecurity = 3
            doc = app.Documents.Open(in_str, ReadOnly=True, ConfirmConversions=False, AddToRecentFiles=False)
            guard = _guardar_instancia(app.ActiveWindow.Hwnd, previous)
            if salida.suffix.lower() == ".docx":
                doc.SaveAs2(out_str, FileFormat=16, AddToRecentFiles=False)
            elif salida.suffix.lower() == ".txt":
                # Algunas versiones de Word ignoran Encoding y guardan en UTF-16.
                text = doc.Content.Text.replace("\r\x07", "\t").replace("\r", "\n")
                salida.write_text(text, encoding="utf-8")
            else:
                doc.ExportAsFixedFormat(OutputFileName=out_str, ExportFormat=17)
            return "office_com:word"

        if ext in EXT_PPT:
            app = win32com.client.DispatchEx("PowerPoint.Application")
            if app.Presentations.Count:
                app = None
                raise RuntimeError("Hay presentaciones abiertas. Usa LibreOffice o cierra PowerPoint primero.")
            app.AutomationSecurity = 3
            doc = app.Presentations.Open(in_str, ReadOnly=True, Untitled=False, WithWindow=False)
            # PowerPoint sin ventana no expone HWND en todas las versiones.
            try:
                guard = _guardar_instancia(app.HWND, previous)
            except (AttributeError, TypeError, pythoncom.com_error):
                # Nunca deducir el PID por el nombre de un proceso del usuario.
                guard = None
            doc.SaveAs(out_str, 32)
            return "office_com:powerpoint"

        if ext in EXT_EXCEL:
            app = win32com.client.DispatchEx("Excel.Application")
            app.Visible = False
            app.DisplayAlerts = False
            app.AutomationSecurity = 3
            guard = _guardar_instancia(app.Hwnd, previous)
            doc = app.Workbooks.Open(in_str, ReadOnly=True, UpdateLinks=0)
            doc.ExportAsFixedFormat(0, out_str)
            return "office_com:excel"

        raise ValueError(f"Extensión no soportada por Office COM: {ext}")
    finally:
        if doc is not None:
            try:
                if ext in EXT_PPT:
                    doc.Close()
                else:
                    doc.Close(False)
            except Exception:
                pass
        if app is not None:
            try:
                if ext not in EXT_PPT or not app.Presentations.Count:
                    app.Quit()
            except Exception:
                pass
        if guard is not None:
            guard.Close()
        pythoncom.CoUninitialize()


def _guardar_instancia(hwnd, previous):
    """Los servidores COM nuevos no heredan el Job Object de Python."""
    import uuid
    import win32api
    import win32con
    import win32job
    import win32process

    if callable(hwnd):
        hwnd = hwnd()
    if not hwnd:
        return None
    _, pid = win32process.GetWindowThreadProcessId(int(hwnd))
    if not pid or pid in previous:
        return None
    handle = win32api.OpenProcess(win32con.PROCESS_SET_QUOTA | win32con.PROCESS_TERMINATE, False, pid)
    try:
        group = win32job.CreateJobObject(None, "DocBridge-" + uuid.uuid4().hex)
        key = win32job.JobObjectExtendedLimitInformation
        limits = win32job.QueryInformationJobObject(group, key)
        limits["BasicLimitInformation"]["LimitFlags"] |= win32job.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        win32job.SetInformationJobObject(group, key, limits)
        win32job.AssignProcessToJobObject(group, handle)
        return group
    finally:
        handle.Close()


def _convertir_con_libreoffice(entrada: Path, salida: Path, soffice: str) -> str:
    salida.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="docbridge_lo_") as tmp:
        tmp_dir = Path(tmp)
        target = salida.suffix.lower()[1:]
        cmd = [
            soffice,
            "-env:UserInstallation=" + (tmp_dir / "profile").as_uri(),
            "--headless",
            "--nologo",
            "--nodefault",
            "--nofirststartwizard",
            "--convert-to",
            "txt:Text (encoded):UTF8" if target == "txt" else target,
            "--outdir",
            str(tmp_dir),
            str(entrada.resolve()),
        ]
        res = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            timeout=180,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if res.returncode != 0:
            raise RuntimeError(res.stderr.strip() or res.stdout.strip() or "LibreOffice devolvió error.")
        generado = tmp_dir / f"{entrada.stem}.{target}"
        if not generado.is_file():
            raise RuntimeError(f"LibreOffice terminó sin generar un archivo {target}.")
        shutil.move(str(generado), str(salida))
    return "libreoffice"


def convertir_office_a_pdf(
    entrada: Path, salida: Path, motor: str = "auto"
) -> dict[str, object]:
    ext = entrada.suffix.lower()
    if ext not in EXT_SOPORTADAS:
        raise ValueError(f"Formato no soportado ({ext}). Usa: {', '.join(sorted(EXT_SOPORTADAS))}")

    info = detectar_motores()
    errores: list[str] = []
    usado = None

    intentar_com = motor in ("auto", "office")
    intentar_lo = motor in ("auto", "libreoffice")

    if intentar_com:
        tipo_app = "word" if ext in EXT_WORD else ("powerpoint" if ext in EXT_PPT else "excel")
        if info["pywin32"] and info["office_com"].get(tipo_app):
            try:
                usado = _convertir_con_office_com(entrada, salida)
            except Exception as exc:
                errores.append(f"Office COM falló: {exc}")
        elif motor == "office":
            raise RuntimeError(
                f"Office COM no disponible para '{tipo_app}' (verifica Microsoft Office y pip install pywin32)."
            )

    if usado is None and intentar_lo:
        soffice = info["libreoffice"]
        if soffice:
            try:
                usado = _convertir_con_libreoffice(entrada, salida, str(soffice))
            except Exception as exc:
                errores.append(f"LibreOffice falló: {exc}")
        elif motor == "libreoffice":
            raise RuntimeError("No se encontró LibreOffice (soffice.exe) en el equipo.")

    if usado is None:
        detalle = " | ".join(errores) if errores else "No se encontró Office COM ni LibreOffice."
        raise RuntimeError(f"No se pudo convertir {entrada.name} a {salida.suffix}. {detalle}")

    return {
        "ok": True,
        "entrada": str(entrada),
        "salida": str(salida),
        "motor": usado,
        "tamano_bytes": salida.stat().st_size if salida.is_file() else 0,
        "advertencias": errores,
    }


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Convierte DOCX/PPTX/XLSX a PDF vectorial usando Office COM o LibreOffice."
    )
    parser.add_argument("entrada", nargs="?", help="Archivo Office de entrada.")
    parser.add_argument("salida", nargs="?", help="Ruta opcional del PDF de salida.")
    parser.add_argument(
        "--motor",
        choices=("auto", "office", "libreoffice"),
        default="auto",
        help="Motor preferido (por defecto: auto).",
    )
    parser.add_argument(
        "--detect",
        action="store_true",
        help="Muestra los motores disponibles en el equipo y sale.",
    )
    parser.add_argument("--json", action="store_true", help="Imprime la respuesta en JSON.")
    args = parser.parse_args()

    if args.detect:
        info = detectar_motores()
        if args.json:
            print(json.dumps(info, ensure_ascii=False))
        else:
            print(json.dumps(info, ensure_ascii=False, indent=2))
        return 0

    if not args.entrada:
        parser.error("Debes indicar un archivo de entrada o usar --detect.")

    entrada = Path(args.entrada).expanduser().resolve()
    if not entrada.is_file():
        msg = {"ok": False, "error": f"No se encontró el archivo: {entrada}"}
        print(json.dumps(msg, ensure_ascii=False) if args.json else msg["error"], file=sys.stderr)
        return 1

    salida = (
        Path(args.salida).expanduser().resolve()
        if args.salida
        else entrada.with_suffix(".pdf")
    )

    try:
        res = convertir_office_a_pdf(entrada, salida, motor=args.motor)
    except Exception as exc:
        msg = {"ok": False, "error": str(exc)}
        print(json.dumps(msg, ensure_ascii=False) if args.json else f"Error: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(res, ensure_ascii=False))
    else:
        print(f"OK ({res['motor']}): {res['salida']} ({res['tamano_bytes']:,} bytes)")
        for adv in res["advertencias"]:
            print(f"Aviso: {adv}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
