import argparse
import contextlib
import importlib.util
import json
import sys
from pathlib import Path

ENGINE_DIR = Path(__file__).resolve().parent
if str(ENGINE_DIR) not in sys.path:
    sys.path.insert(0, str(ENGINE_DIR))

import office_a_pdf
import pdf_a_docx
import pdf_a_pptx
import pdf_a_xlsx
import pdf_tools


def verificar_modulos() -> dict[str, bool]:
    paquetes = ("pymupdf", "pdf2docx", "docx", "pptx", "openpyxl", "PIL", "win32com")
    return {pkg: importlib.util.find_spec(pkg) is not None for pkg in paquetes}


def cmd_health(_args) -> dict:
    mods = verificar_modulos()
    motores = office_a_pdf.detectar_motores()
    return {
        "ok": True,
        "python": sys.executable,
        "python_version": sys.version.split()[0],
        "modulos": mods,
        "listo_pdf_core": mods["pymupdf"] and mods["PIL"],
        "listo_docx": mods["pymupdf"] and mods["pdf2docx"] and mods["docx"],
        "listo_pptx": mods["pymupdf"] and mods["pptx"] and mods["PIL"],
        "listo_xlsx": mods["pymupdf"] and mods["openpyxl"],
        "office": motores,
    }


def cmd_pdf_to_docx(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    if not pdf_path.is_file():
        raise FileNotFoundError(f"No se encontró el archivo: {pdf_path}")

    docx_path = (
        Path(args.salida).expanduser().resolve()
        if args.salida
        else pdf_path.with_name(f"{pdf_path.stem}_convertido.docx")
    )
    reporte_path = docx_path.with_name(f"{docx_path.stem}_reporte.txt")

    argv = ["pdf_a_docx.py", str(pdf_path), str(docx_path)]
    if args.con_tablas_stream:
        argv.append("--con-tablas-stream")
    if args.sin_limpiar_vinetas:
        argv.append("--sin-limpiar-vinetas")

    old_argv = sys.argv
    try:
        sys.argv = argv
        with contextlib.redirect_stdout(sys.stderr):
            rc = pdf_a_docx.main()
    finally:
        sys.argv = old_argv

    if rc != 0:
        raise RuntimeError("La conversión PDF -> DOCX terminó con error.")

    reporte = reporte_path.read_text(encoding="utf-8") if reporte_path.is_file() else ""
    return {
        "ok": True,
        "operacion": "pdf-to-docx",
        "entrada": str(pdf_path),
        "salida": str(docx_path),
        "tamano_bytes": docx_path.stat().st_size if docx_path.is_file() else 0,
        "reporte_path": str(reporte_path),
        "reporte": reporte,
    }


def cmd_pdf_to_pptx(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    if not pdf_path.is_file():
        raise FileNotFoundError(f"No se encontró el archivo: {pdf_path}")

    pptx_path = (
        Path(args.salida).expanduser().resolve()
        if args.salida
        else pdf_path.with_name(f"{pdf_path.stem}_presentacion.pptx")
    )
    reporte_path = pptx_path.with_name(f"{pptx_path.stem}_reporte.txt")

    with contextlib.redirect_stdout(sys.stderr):
        reporte = pdf_a_pptx.convertir_pdf_a_pptx(
            pdf_path,
            pptx_path,
            invertir_rotacion_img=bool(args.invertir_rotacion_img),
        )
    reporte_path.write_text(reporte, encoding="utf-8")

    return {
        "ok": True,
        "operacion": "pdf-to-pptx",
        "entrada": str(pdf_path),
        "salida": str(pptx_path),
        "tamano_bytes": pptx_path.stat().st_size if pptx_path.is_file() else 0,
        "reporte_path": str(reporte_path),
        "reporte": reporte,
    }


def cmd_pdf_to_xlsx(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    if not pdf_path.is_file():
        raise FileNotFoundError(f"No se encontró el archivo: {pdf_path}")

    xlsx_path = (
        Path(args.salida).expanduser().resolve()
        if args.salida
        else pdf_path.with_name(f"{pdf_path.stem}_tablas.xlsx")
    )
    with contextlib.redirect_stdout(sys.stderr):
        res = pdf_a_xlsx.extraer_tablas_a_xlsx(pdf_path, xlsx_path, una_hoja=bool(args.una_hoja))

    reporte_path = xlsx_path.with_name(f"{xlsx_path.stem}_reporte.txt")
    lineas = [
        f"Archivo origen  : {pdf_path.name}",
        f"Archivo salida  : {xlsx_path.name}",
        f"Páginas PDF     : {res['paginas']}",
        f"Tablas extraídas: {res['tablas_extraidas']}",
        "",
        "=== Alertas ===",
    ]
    if res["alertas"]:
        lineas.extend(f"- {a}" for a in res["alertas"])
    else:
        lineas.append("- Sin alertas.")
    reporte = "\n".join(lineas) + "\n"
    reporte_path.write_text(reporte, encoding="utf-8")

    res["operacion"] = "pdf-to-xlsx"
    res["tamano_bytes"] = xlsx_path.stat().st_size if xlsx_path.is_file() else 0
    res["reporte_path"] = str(reporte_path)
    res["reporte"] = reporte
    return res


def cmd_office_to_pdf(args) -> dict:
    entrada = Path(args.entrada).expanduser().resolve()
    if not entrada.is_file():
        raise FileNotFoundError(f"No se encontró el archivo: {entrada}")

    salida = (
        Path(args.salida).expanduser().resolve()
        if args.salida
        else entrada.with_suffix(".pdf")
    )
    with contextlib.redirect_stdout(sys.stderr):
        res = office_a_pdf.convertir_office_a_pdf(entrada, salida, motor=args.motor)
    res["operacion"] = "office-to-pdf"
    return res


def _configurar_utf8() -> None:
    for stream in (sys.stdout, sys.stderr):
        reconfigure = getattr(stream, "reconfigure", None)
        if callable(reconfigure):
            reconfigure(encoding="utf-8", errors="replace")


def _ejecutar_pdf_tool(rest: list[str]) -> dict:
    tool_parser = pdf_tools.construir_parser()
    if rest and rest[0] == "--":
        rest = rest[1:]
    if not rest:
        raise ValueError("Debes indicar un subcomando de pdf_tools (ej. inspect, merge, split, compress).")
    tool_ns = tool_parser.parse_args(rest)
    with contextlib.redirect_stdout(sys.stderr):
        return tool_ns.func(tool_ns)


def cmd_pdf_tool(args) -> dict:
    return _ejecutar_pdf_tool(list(args.tool_args))


def main() -> int:
    _configurar_utf8()

    if len(sys.argv) >= 2 and sys.argv[1] == "pdf":
        try:
            res = _ejecutar_pdf_tool(sys.argv[2:])
            print(json.dumps(res, ensure_ascii=False))
            return 0
        except SystemExit as exc:
            code = exc.code if isinstance(exc.code, int) else 1
            if code != 0:
                print(json.dumps({"ok": False, "error": "Argumentos inválidos en subcomando pdf."}, ensure_ascii=False))
            return code
        except Exception as exc:
            print(json.dumps({"ok": False, "error": str(exc)}, ensure_ascii=False))
            return 1

    parser = argparse.ArgumentParser(description="Motor unificado JSON para DocBridge.")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("health", help="Verifica Python, librerías y motores Office/LibreOffice.")
    p.set_defaults(func=cmd_health)

    p = sub.add_parser("pdf-to-docx")
    p.add_argument("pdf")
    p.add_argument("salida", nargs="?")
    p.add_argument("--con-tablas-stream", action="store_true")
    p.add_argument("--sin-limpiar-vinetas", action="store_true")
    p.set_defaults(func=cmd_pdf_to_docx)

    p = sub.add_parser("pdf-to-pptx")
    p.add_argument("pdf")
    p.add_argument("salida", nargs="?")
    p.add_argument("--invertir-rotacion-img", action="store_true")
    p.set_defaults(func=cmd_pdf_to_pptx)

    p = sub.add_parser("pdf-to-xlsx")
    p.add_argument("pdf")
    p.add_argument("salida", nargs="?")
    p.add_argument("--una-hoja", action="store_true")
    p.set_defaults(func=cmd_pdf_to_xlsx)

    p = sub.add_parser("office-to-pdf")
    p.add_argument("entrada")
    p.add_argument("salida", nargs="?")
    p.add_argument("--motor", choices=("auto", "office", "libreoffice"), default="auto")
    p.set_defaults(func=cmd_office_to_pdf)

    p = sub.add_parser("pdf", help="Reenvía cualquier subcomando de pdf_tools.py.")
    p.add_argument("tool_args", nargs=argparse.REMAINDER)
    p.set_defaults(func=cmd_pdf_tool)

    args = parser.parse_args()
    try:
        res = args.func(args)
        print(json.dumps(res, ensure_ascii=False))
        return 0
    except Exception as exc:
        print(json.dumps({"ok": False, "error": str(exc)}, ensure_ascii=False))
        return 1


if __name__ == "__main__":
    raise SystemExit(main())