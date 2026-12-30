from runtime import progress
import argparse
import json
import re
import sys
from pathlib import Path

import pymupdf
from openpyxl import Workbook
from openpyxl.styles import Alignment, Font, PatternFill
from openpyxl.utils import get_column_letter

RE_XML_INVALID = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\ufffc]")


def limpiar_celda(val) -> str:
    if val is None:
        return ""
    texto = RE_XML_INVALID.sub("", str(val))
    texto = re.sub(r"[ \t]+", " ", texto)
    return texto.strip()


def extraer_tablas_a_xlsx(pdf_path: Path, xlsx_path: Path, una_hoja: bool = False) -> dict:
    wb = Workbook()
    hoja_resumen = wb.active
    hoja_resumen.title = "Resumen_Auditoria"

    estilo_header_font = Font(bold=True, color="FFFFFF")
    estilo_header_fill = PatternFill("solid", fgColor="1F4E78")
    alineacion = Alignment(vertical="top", wrap_text=True)

    tablas_info: list[dict] = []
    alertas: list[str] = []
    hoja_unica = wb.create_sheet("Tablas") if una_hoja else None
    fila_cursor = 1

    with pymupdf.open(str(pdf_path)) as doc:
        total_paginas = len(doc)
        for idx, page in enumerate(doc):
            progress(idx, len(doc), "Convirtiendo tablas")
            hoja = idx + 1
            try:
                encontradas = page.find_tables().tables
            except Exception:
                encontradas = []

            for t_idx, tabla in enumerate(encontradas, start=1):
                filas_raw = tabla.extract() or []
                if not filas_raw:
                    continue

                tiene_nulos = any(c is None for f in filas_raw for c in f)
                filas = [[limpiar_celda(c) for c in f] for f in filas_raw]
                if not any(any(c for c in f) for f in filas):
                    continue

                max_cols = max(len(f) for f in filas)
                nombre_hoja = f"P{hoja}_T{t_idx}"[:31]

                if una_hoja and hoja_unica is not None:
                    ws = hoja_unica
                    ws.cell(row=fila_cursor, column=1, value=f"Hoja {hoja} — Tabla {t_idx}").font = Font(bold=True)
                    fila_cursor += 1
                    inicio_fila = fila_cursor
                else:
                    ws = wb.create_sheet(title=nombre_hoja)
                    inicio_fila = 1

                for r_i, fila in enumerate(filas):
                    row_num = inicio_fila + r_i
                    for c_i, val in enumerate(fila, start=1):
                        celda = ws.cell(row=row_num, column=c_i, value=val)
                        celda.data_type = "s"
                        celda.alignment = alineacion
                        if r_i == 0:
                            celda.font = estilo_header_font
                            celda.fill = estilo_header_fill

                if not una_hoja:
                    ws.freeze_panes = "A2"
                    for c_i in range(1, max_cols + 1):
                        max_len = max((len(f[c_i - 1]) if c_i - 1 < len(f) else 0 for f in filas), default=10)
                        ws.column_dimensions[get_column_letter(c_i)].width = min(max(max_len + 4, 12), 55)
                else:
                    fila_cursor = inicio_fila + len(filas) + 2

                tablas_info.append({
                    "pagina": hoja,
                    "tabla": t_idx,
                    "hoja_excel": "Tablas" if una_hoja else nombre_hoja,
                    "filas": len(filas),
                    "columnas": max_cols,
                    "celdas_combinadas_o_nulas": tiene_nulos,
                })
                if tiene_nulos:
                    alertas.append(
                        f"Hoja {hoja}, tabla {t_idx}: contiene celdas combinadas o vacías irregulares; revisar en '{nombre_hoja}'."
                    )

    if una_hoja and hoja_unica is not None:
        for c_i in range(1, 20):
            hoja_unica.column_dimensions[get_column_letter(c_i)].width = 28

    hoja_resumen.append(["Archivo origen", pdf_path.name])
    hoja_resumen.append(["Páginas PDF", total_paginas])
    hoja_resumen.append(["Tablas extraídas", len(tablas_info)])
    hoja_resumen.append([])
    hoja_resumen.append(["Página", "Tabla", "Hoja Excel", "Filas", "Columnas", "Celdas irregulares"])
    for c_i in range(1, 7):
        celda = hoja_resumen.cell(row=5, column=c_i)
        celda.font = estilo_header_font
        celda.fill = estilo_header_fill
    for info in tablas_info:
        hoja_resumen.append([
            info["pagina"],
            info["tabla"],
            info["hoja_excel"],
            info["filas"],
            info["columnas"],
            "Sí" if info["celdas_combinadas_o_nulas"] else "No",
        ])
    for col, ancho in (("A", 18), ("B", 16), ("C", 18), ("D", 10), ("E", 12), ("F", 22)):
        hoja_resumen.column_dimensions[col].width = ancho

    xlsx_path.parent.mkdir(parents=True, exist_ok=True)
    wb.save(str(xlsx_path))

    return {
        "ok": True,
        "entrada": str(pdf_path),
        "salida": str(xlsx_path),
        "paginas": total_paginas,
        "tablas_extraidas": len(tablas_info),
        "alertas": alertas,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Extrae tablas de un PDF a Excel (.xlsx).")
    parser.add_argument("pdf", help="Ruta al PDF de entrada.")
    parser.add_argument("salida", nargs="?", help="Ruta opcional del .xlsx de salida.")
    parser.add_argument("--una-hoja", action="store_true", help="Coloca todas las tablas en una sola pestaña.")
    parser.add_argument("--json", action="store_true", help="Devuelve salida en formato JSON.")
    args = parser.parse_args()

    pdf_path = Path(args.pdf).expanduser().resolve()
    if not pdf_path.is_file():
        err = {"ok": False, "error": f"No se encontró el archivo: {pdf_path}"}
        print(json.dumps(err, ensure_ascii=False) if args.json else err["error"], file=sys.stderr)
        return 1

    xlsx_path = (
        Path(args.salida).expanduser().resolve()
        if args.salida
        else pdf_path.with_name(f"{pdf_path.stem}_tablas.xlsx")
    )

    try:
        res = extraer_tablas_a_xlsx(pdf_path, xlsx_path, una_hoja=args.una_hoja)
    except Exception as exc:
        err = {"ok": False, "error": str(exc)}
        print(json.dumps(err, ensure_ascii=False) if args.json else f"Error: {exc}", file=sys.stderr)
        return 1

    reporte_path = xlsx_path.with_name(f"{xlsx_path.stem}_reporte.txt")
    lineas = [
        f"Archivo origen  : {pdf_path.name}",
        f"Archivo salida  : {xlsx_path.name}",
        f"Páginas PDF     : {res['paginas']}",
        f"Tablas extraídas: {res['tablas_extraidas']}",
        "",
        "=== Alertas ===",
    ]
    lineas.extend(f"- {a}" for a in res["alertas"]) if res["alertas"] else lineas.append("- Sin alertas.")
    reporte_path.write_text("\n".join(lineas) + "\n", encoding="utf-8")

    if args.json:
        print(json.dumps(res, ensure_ascii=False))
    else:
        print("\n".join(lineas))
        print(f"Reporte guardado en: {reporte_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())