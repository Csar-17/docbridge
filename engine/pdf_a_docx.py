from runtime import progress
import argparse
import collections
import re
import warnings
import zipfile
from pathlib import Path

warnings.filterwarnings("ignore", category=FutureWarning, module=r"fitz")

try:
    import winreg
except ImportError:
    winreg = None

import pymupdf
from docx import Document
from docx.oxml.ns import qn
from docx.table import Table
from docx.text.paragraph import Paragraph
from pdf2docx import Converter

SUFIJOS_FUENTE = (
    "psmt", "mt", "ps", "bolditalic", "boldoblique", "semibold", "demibold",
    "extrabold", "ultralight", "extralight", "semicn", "regular", "normal",
    "roman", "medium", "italic", "oblique", "bold", "light", "black", "heavy",
    "thin", "condensed", "cond", "narrow", "std", "itc", "bi", "bd", "it",
)

PREFIJOS_FUENTES_IGNORADAS = (
    "symbol", "zapfdingbats", "wingdings", "webdings", "marlett",
)


def normalizar_fuente(nombre: str) -> str:
    limpio = re.sub(r"^[A-Z]{6}\+", "", nombre.strip())
    limpio = re.sub(r"\([^)]*\)", "", limpio).lower()
    limpio = re.sub(r"[\s_\-,]+", "", limpio)
    cambio = True
    while cambio and limpio:
        cambio = False
        for suf in SUFIJOS_FUENTE:
            if limpio.endswith(suf) and len(limpio) > len(suf) + 3:
                limpio = limpio[: -len(suf)]
                cambio = True
                break
    return limpio


def familia_fuente(nombre_limpio: str) -> str:
    return nombre_limpio.split("-", 1)[0].strip() or nombre_limpio


def es_fuente_ignorada(norm: str) -> bool:
    return any(norm.startswith(pref) for pref in PREFIJOS_FUENTES_IGNORADAS)


def cargar_fuentes_windows() -> set[str]:
    if winreg is None:
        return set()
    nombres: set[str] = set()
    rutas = [
        (winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts"),
        (winreg.HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts"),
    ]
    for hive, subkey in rutas:
        try:
            with winreg.OpenKey(hive, subkey) as key:
                i = 0
                while True:
                    try:
                        valor, _, _ = winreg.EnumValue(key, i)
                    except OSError:
                        break
                    i += 1
                    base = normalizar_fuente(valor)
                    if base:
                        nombres.add(base)
                    primera = valor.split("(")[0].strip()
                    for parte in primera.split("&"):
                        norm = normalizar_fuente(parte)
                        if norm:
                            nombres.add(norm)
        except OSError:
            continue
    return nombres


def clasificar_caracter(ch: str) -> str | None:
    code = ord(ch)
    if ch == "\ufffd" or (0xE000 <= code <= 0xF8FF):
        return "corrupto"
    if code < 32 and ch not in "\t\n\r":
        return "control"
    return None


def formatear_rangos(paginas: list[int]) -> str:
    if not paginas:
        return ""
    unicas = sorted(set(paginas))
    rangos: list[str] = []
    ini = fin = unicas[0]
    for p in unicas[1:]:
        if p == fin + 1:
            fin = p
        else:
            rangos.append(str(ini) if ini == fin else f"{ini}–{fin}")
            ini = fin = p
    rangos.append(str(ini) if ini == fin else f"{ini}–{fin}")
    return ", ".join(rangos)


def parece_pagina_multicolumna(bloques: list[dict], pw: float, ph: float) -> bool:
    izq: list[tuple[float, float]] = []
    der: list[tuple[float, float]] = []
    for b in bloques:
        if b.get("type") != 0:
            continue
        x0, y0, x1, y1 = b.get("bbox", (0, 0, 0, 0))
        if y0 < ph * 0.08 or y1 > ph * 0.93:
            continue
        w = x1 - x0
        if w > pw * 0.52 or w < pw * 0.14:
            continue
        texto = "".join(
            s.get("text", "")
            for lin in b.get("lines", [])
            for s in lin.get("spans", [])
        )
        if len("".join(texto.split())) < 45:
            continue
        if x1 <= pw * 0.53:
            izq.append((y0, y1))
        elif x0 >= pw * 0.47:
            der.append((y0, y1))

    if not izq or not der:
        return False
    solapes = 0
    for ay0, ay1 in izq:
        if any(min(ay1, by1) - max(ay0, by0) > 18.0 for by0, by1 in der):
            solapes += 1
    return solapes >= 2


def auditar_pdf(pdf_path: Path) -> tuple[dict[str, int], list[str], list[str]]:
    fuentes_sistema = cargar_fuentes_windows()
    fuentes_faltantes: dict[str, dict[str, object]] = {}
    controles_invisibles: collections.Counter[int] = collections.Counter()
    pags_controles: set[int] = set()
    pags_tablas_complejas: list[int] = []
    pags_multicolumna: list[int] = []
    pags_horizontales = 0
    alertas: list[str] = []
    notas: list[str] = []
    resumen = {"paginas": 0, "chars": 0, "tablas": 0, "imagenes": 0, "escaneadas": 0}

    with pymupdf.open(str(pdf_path)) as doc:
        resumen["paginas"] = len(doc)

        for idx_pag, page in enumerate(doc):
            hoja = idx_pag + 1
            pw, ph = float(page.rect.width), float(page.rect.height)
            if pw > ph * 1.1:
                pags_horizontales += 1
            area_pag = max(abs(pw * ph), 1.0)
            datos = page.get_text("dict")
            bloques = datos.get("blocks", [])

            chars_pag = 0
            max_img_ratio = 0.0
            total_img_ratio = 0.0
            imgs_pag = 0
            num_parrafo = 0

            for b in bloques:
                if b.get("type") == 1:
                    imgs_pag += 1
                    x0, y0, x1, y1 = b.get("bbox", (0, 0, 0, 0))
                    ratio = abs((x1 - x0) * (y1 - y0)) / area_pag
                    max_img_ratio = max(max_img_ratio, ratio)
                    total_img_ratio += ratio
                    continue

                if b.get("type") != 0:
                    continue

                texto_bloque_parts: list[str] = []
                corruptos_en_bloque: list[tuple[str, str]] = []
                rotado_en_bloque = False

                for linea in b.get("lines", []):
                    direccion = linea.get("dir", (1.0, 0.0))
                    if abs(direccion[0]) < 0.2 and abs(direccion[1]) > 0.8:
                        rotado_en_bloque = True

                    for span in linea.get("spans", []):
                        txt = span.get("text", "")
                        if not txt:
                            continue
                        texto_bloque_parts.append(txt)

                        for ch in txt:
                            tipo = clasificar_caracter(ch)
                            if tipo == "corrupto":
                                corruptos_en_bloque.append((f"U+{ord(ch):04X}", txt.strip()[:45]))
                                break
                            if tipo == "control":
                                controles_invisibles[ord(ch)] += 1
                                pags_controles.add(hoja)

                        fuente_raw = span.get("font", "")
                        nombre_limpio = re.sub(r"^[A-Z]{6}\+", "", fuente_raw)
                        norm = normalizar_fuente(nombre_limpio)
                        if (
                            fuentes_sistema
                            and norm
                            and not es_fuente_ignorada(norm)
                            and norm not in fuentes_sistema
                            and txt.strip()
                        ):
                            fam = familia_fuente(nombre_limpio)
                            info = fuentes_faltantes.setdefault(
                                fam, {"variantes": set(), "primera_hoja": hoja}
                            )
                            info["variantes"].add(nombre_limpio)

                texto_bloque = " ".join(texto_bloque_parts).strip()
                if not texto_bloque:
                    continue

                num_parrafo += 1
                chars_pag += len("".join(texto_bloque.split()))

                if corruptos_en_bloque:
                    code_pt, muestra = corruptos_en_bloque[0]
                    muestra_limpia = muestra.replace("\n", " ")
                    alertas.append(
                        f"Hoja {hoja}, párrafo {num_parrafo}: carácter no estándar ({code_pt}) "
                        f"cerca de \"{muestra_limpia}\"."
                    )

                if rotado_en_bloque:
                    alertas.append(
                        f"Hoja {hoja}, párrafo {num_parrafo}: texto vertical o rotado; "
                        f"conviene revisar su orientación en el .docx."
                    )

            resumen["chars"] += chars_pag
            resumen["imagenes"] += imgs_pag

            if chars_pag < 25 and (max_img_ratio >= 0.45 or total_img_ratio >= 0.60):
                resumen["escaneadas"] += 1
                alertas.append(
                    f"Hoja {hoja}: parece escaneada o compuesta por imágenes (sin texto nativo "
                    f"extraíble). No se inventó texto; requeriría OCR opcional."
                )
            elif chars_pag < 30:
                try:
                    trazos = len(page.get_drawings())
                except Exception:
                    trazos = 0
                if trazos >= 250:
                    alertas.append(
                        f"Hoja {hoja}: poco texto nativo ({chars_pag} caracteres) y {trazos} "
                        f"trazos vectoriales; posible texto convertido a curvas/dibujo."
                    )

            tiene_tabla_pag = False
            try:
                tabs = page.find_tables()
                for tabla in tabs.tables:
                    tiene_tabla_pag = True
                    resumen["tablas"] += 1
                    filas = tabla.extract() or []
                    tiene_nulos = any(c is None for fila in filas for c in fila)
                    max_cols = max((len(fila) for fila in filas), default=0)
                    if tiene_nulos or max_cols > 10:
                        pags_tablas_complejas.append(hoja)
                        break
            except Exception:
                pass

            if not tiene_tabla_pag and parece_pagina_multicolumna(bloques, pw, ph):
                pags_multicolumna.append(hoja)

    if resumen["paginas"] > 0 and (pags_horizontales / resumen["paginas"]) >= 0.7:
        alertas.insert(
            0,
            f"Aviso de formato: {pags_horizontales}/{resumen['paginas']} páginas son horizontales "
            f"(parece presentación); suele quedar mucho mejor usando pdf_a_pptx.py.",
        )

    if pags_multicolumna:
        alertas.append(
            f"Hojas {formatear_rangos(pags_multicolumna)}: posible diseño en 2 columnas o recuadro "
            f"lateral; conviene revisar el orden de lectura en Word."
        )

    if pags_tablas_complejas:
        alertas.append(
            f"Hojas {formatear_rangos(pags_tablas_complejas)}: tablas complejas "
            f"(celdas combinadas o >10 columnas); conviene revisar alineación en Word."
        )

    for fam, info in sorted(fuentes_faltantes.items()):
        variantes = sorted(info["variantes"])
        hoja_ini = info["primera_hoja"]
        detalle = (
            f"\"{variantes[0]}\""
            if len(variantes) == 1
            else f"\"{fam}\" ({len(variantes)} variantes: {', '.join(variantes[:3])}"
            + ("..." if len(variantes) > 3 else "")
            + ")"
        )
        alertas.append(
            f"Desde hoja {hoja_ini}: fuente no instalada {detalle}; "
            f"Word podría sustituirla y mover saltos de línea."
        )

    if controles_invisibles:
        codigos = ", ".join(f"U+{c:04X} ({n})" for c, n in controles_invisibles.most_common(5))
        notas.append(
            f"Se detectaron caracteres de control invisibles de maquetación ({codigos}) en hojas "
            f"{formatear_rangos(list(pags_controles))}; no implican texto ilegible."
        )

    return resumen, alertas, notas


def _contar_en_elemento(container, parent, vistas_tc: set, total_tablas: list[int]) -> int:
    chars = 0
    for child in container.iterchildren():
        tag = child.tag
        if tag == qn("w:p"):
            p = Paragraph(child, parent)
            if p.text.strip():
                chars += len("".join(p.text.split()))
        elif tag == qn("w:tbl"):
            total_tablas[0] += 1
            tbl = Table(child, parent)
            for row in tbl.rows:
                for cell in row.cells:
                    if cell._tc in vistas_tc:
                        continue
                    vistas_tc.add(cell._tc)
                    chars += _contar_en_elemento(cell._tc, cell, vistas_tc, total_tablas)
    return chars


def _iterar_parrafos_todos(doc: Document):
    for p in doc.paragraphs:
        yield p
    vistas_tc = set()
    pila = list(doc.tables)
    while pila:
        tbl = pila.pop()
        for row in tbl.rows:
            for cell in row.cells:
                if cell._tc in vistas_tc:
                    continue
                vistas_tc.add(cell._tc)
                for p in cell.paragraphs:
                    yield p
                pila.extend(cell.tables)


def limpiar_vinetas_docx(docx_path: Path) -> int:
    doc = Document(str(docx_path))
    cambios = 0
    for p in _iterar_parrafos_todos(doc):
        runs = p.runs
        for i, run in enumerate(runs):
            txt = run.text
            if not txt:
                continue
            nuevo = txt.replace("\u0084", "•")
            nuevo = re.sub(r"([●•])([^\s●•.,;:)\]])", r"\1 \2", nuevo)
            if nuevo != txt:
                run.text = nuevo
                cambios += 1
            if run.text.endswith(("●", "•")):
                for sig in runs[i + 1 :]:
                    if not sig.text:
                        continue
                    if re.match(r"[^\s●•.,;:)\]]", sig.text):
                        sig.text = " " + sig.text
                        cambios += 1
                    break
    if cambios:
        doc.save(str(docx_path))
    return cambios


def auditar_docx(docx_path: Path) -> dict[str, int]:
    doc = Document(str(docx_path))
    vistas_tc = set()
    total_tablas = [0]

    chars_cuerpo = _contar_en_elemento(doc.element.body, doc, vistas_tc, total_tablas)

    chars_hf = 0
    partes_vistas = set()
    for sec in doc.sections:
        for hf in (
            sec.header, sec.footer,
            sec.first_page_header, sec.first_page_footer,
            sec.even_page_header, sec.even_page_footer,
        ):
            if hf is None or hf.is_linked_to_previous:
                continue
            nombre_parte = getattr(hf.part, "partname", id(hf))
            if nombre_parte in partes_vistas:
                continue
            partes_vistas.add(nombre_parte)
            chars_hf += _contar_en_elemento(hf._element, hf, vistas_tc, total_tablas)

    with zipfile.ZipFile(docx_path, "r") as zf:
        imagenes = [
            n for n in zf.namelist()
            if n.startswith("word/media/") and not n.endswith("/")
        ]

    return {
        "tablas": total_tablas[0],
        "imagenes": len(imagenes),
        "chars_cuerpo": chars_cuerpo,
        "chars_hf": chars_hf,
        "chars": chars_cuerpo + chars_hf,
    }


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Convierte PDF digital a DOCX editable con auditoría de fidelidad."
    )
    parser.add_argument("pdf", help="Ruta al archivo PDF de entrada.")
    parser.add_argument("salida", nargs="?", help="Ruta opcional del DOCX de salida.")
    parser.add_argument(
        "--con-tablas-stream",
        action="store_true",
        help="Activa tablas sin bordes de pdf2docx (por defecto están desactivadas para reducir tablas falsas).",
    )
    parser.add_argument(
        "--sin-limpiar-vinetas",
        action="store_true",
        help="Desactiva la limpieza automática de viñetas (U+0084 y espacios tras ●/•).",
    )
    args = parser.parse_args()

    pdf_path = Path(args.pdf).expanduser().resolve()
    if not pdf_path.is_file():
        print(f"No se encontró el archivo: {pdf_path}")
        return 1

    docx_path = (
        Path(args.salida).expanduser().resolve()
        if args.salida
        else pdf_path.with_name(f"{pdf_path.stem}_convertido.docx")
    )
    reporte_path = docx_path.with_name(f"{docx_path.stem}_reporte.txt")

    print(f"1/3 Auditando PDF: {pdf_path.name} ...")
    res_pdf, alertas, notas = auditar_pdf(pdf_path)

    progress(1, 3, "Convirtiendo a DOCX")
    print(f"2/3 Convirtiendo a DOCX: {docx_path.name} ...")
    kwargs: dict[str, object] = {}
    cv = Converter(str(pdf_path))
    try:
        defaults = getattr(cv, "default_settings", {}) or {}
        if not args.con_tablas_stream:
            if "parse_stream_table" in defaults:
                kwargs["parse_stream_table"] = False
                notas.append("Modo aplicado: parse_stream_table=False (sin tablas sin bordes).")
        else:
            notas.append("Modo aplicado: tablas sin bordes activadas (parse_stream_table=True).")
        cv.convert(str(docx_path), start=0, end=None, **kwargs)
    finally:
        cv.close()

    if not args.sin_limpiar_vinetas:
        ajustes = limpiar_vinetas_docx(docx_path)
        notas.append(f"Limpieza de viñetas: {ajustes} fragmento(s) ajustado(s) sin perder formato.")

    progress(2, 3, "Verificando el DOCX")
    print("3/3 Verificando resultado en .docx ...")
    res_docx = auditar_docx(docx_path)

    if res_pdf["chars"] > 0:
        retencion = (res_docx["chars"] / res_pdf["chars"]) * 100
        if retencion < 90.0:
            alertas.append(
                f"Verificación global: el .docx retuvo aprox. {retencion:.1f}% de los caracteres "
                f"nativos del PDF ({res_docx['chars']} de {res_pdf['chars']})."
            )
    else:
        retencion = 100.0 if res_docx["chars"] == 0 else 0.0

    lineas_reporte = [
        f"Archivo origen : {pdf_path.name}",
        f"Archivo salida : {docx_path.name}",
        f"Páginas        : {res_pdf['paginas']} (escaneadas aprox.: {res_pdf['escaneadas']})",
        f"Caracteres PDF : {res_pdf['chars']} | DOCX: {res_docx['chars']} "
        f"(cuerpo: {res_docx['chars_cuerpo']}, header/footer: {res_docx['chars_hf']}) "
        f"— {retencion:.1f}%",
        f"Tablas PDF     : {res_pdf['tablas']} | DOCX: {res_docx['tablas']}",
        f"Imágenes PDF   : {res_pdf['imagenes']} | DOCX (word/media): {res_docx['imagenes']}",
        "",
        "=== Alertas y zonas a revisar ===",
    ]
    if alertas:
        lineas_reporte.extend(f"- {a}" for a in alertas)
    else:
        lineas_reporte.append(
            "- Sin alertas: el texto nativo, las fuentes e imágenes se procesaron sin incidencias detectables."
        )

    if notas:
        lineas_reporte.extend(["", "=== Notas técnicas ==="])
        lineas_reporte.extend(f"- {n}" for n in notas)

    texto_reporte = "\n".join(lineas_reporte) + "\n"
    reporte_path.write_text(texto_reporte, encoding="utf-8")

    print("\n" + texto_reporte)
    print(f"Reporte guardado en: {reporte_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())