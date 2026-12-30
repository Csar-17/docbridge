from runtime import progress
import argparse
import io
import math
import re
import warnings
from pathlib import Path

from PIL import Image, ImageDraw

warnings.filterwarnings("ignore", category=FutureWarning, module=r"fitz")

import pymupdf
from pptx import Presentation
from pptx.dml.color import RGBColor
from pptx.enum.shapes import MSO_SHAPE
from pptx.util import Pt

RE_XML_INVALID = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\ufffc]")


def color_int_a_rgb(c: int) -> RGBColor:
    return RGBColor((c >> 16) & 255, (c >> 8) & 255, c & 255)


def color_tupla_a_tuple(val) -> tuple[int, int, int] | None:
    if not val:
        return None
    if len(val) == 1:
        g = val[0]
        v = int(round(g * 255)) if g <= 1.0 else int(round(g))
        v = max(0, min(255, v))
        return (v, v, v)
    if len(val) == 3:
        m = max(val)
        vals = [int(round(x * 255)) if m <= 1.0 else int(round(x)) for x in val]
        return tuple(max(0, min(255, x)) for x in vals)
    if len(val) == 4:
        c, m, y, k = val
        r = int(round(255 * (1 - min(1.0, c + k))))
        g = int(round(255 * (1 - min(1.0, m + k))))
        b = int(round(255 * (1 - min(1.0, y + k))))
        return (max(0, min(255, r)), max(0, min(255, g)), max(0, min(255, b)))
    return None


def color_tupla_a_rgb(val) -> RGBColor | None:
    rgb = color_tupla_a_tuple(val)
    return RGBColor(rgb[0], rgb[1], rgb[2]) if rgb else None


def color_tupla_a_rgba(val, opacity) -> tuple[int, int, int, int] | None:
    rgb = color_tupla_a_tuple(val)
    if rgb is None:
        return None
    op = 1.0 if opacity is None else float(opacity)
    alpha = max(0, min(255, int(round(op * 255))))
    return (rgb[0], rgb[1], rgb[2], alpha) if alpha > 0 else None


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


def limpiar_fuente(nombre: str) -> tuple[str, bool, bool]:
    limpio = re.sub(r"^[A-Z]{6}\+", "", (nombre or "").strip())
    lower = limpio.lower()
    es_bold = "bold" in lower or "black" in lower or "heavy" in lower
    es_italic = "italic" in lower or "oblique" in lower
    familia = limpio.split("-", 1)[0].strip() or "Arial"
    return familia, es_bold, es_italic


def parece_presentacion(doc) -> tuple[bool, str]:
    total = len(doc)
    if total == 0:
        return False, "Documento vacío."
    horizontales = 0
    densidad_baja = 0
    for page in doc:
        r = page.rect
        if r.width > r.height * 1.1:
            horizontales += 1
        chars = len("".join(page.get_text("text").split()))
        if chars < 1200:
            densidad_baja += 1
    pct_h = (horizontales / total) * 100
    pct_b = (densidad_baja / total) * 100
    es_deck = pct_h >= 70.0
    razon = (
        f"{horizontales}/{total} páginas horizontales ({pct_h:.0f}%), "
        f"{densidad_baja}/{total} con densidad tipo diapositiva (<1200 caracteres, {pct_b:.0f}%)."
    )
    return es_deck, razon


def extraer_bytes_imagen(
    doc, info: dict, bbox_clamped: tuple[float, float, float, float]
) -> tuple[bytes | None, str]:
    x0, y0, x1, y1 = bbox_clamped
    w, h = x1 - x0, y1 - y0
    xref = int(info.get("xref") or 0)

    if xref == 0:
        if w < 4.0 or h < 4.0:
            return None, "micro"
        return None, "sin_xref"

    smask = int(info.get("smask") or 0)
    try:
        if smask:
            base = pymupdf.Pixmap(doc, xref)
            mask = pymupdf.Pixmap(doc, smask)
            if base.colorspace and base.colorspace.n > 3:
                base = pymupdf.Pixmap(pymupdf.csRGB, base)
            if base.alpha:
                base = pymupdf.Pixmap(base, 0)
            if mask.colorspace and mask.colorspace.n > 1:
                mask = pymupdf.Pixmap(pymupdf.csGRAY, mask)
            base_img = Image.open(io.BytesIO(base.tobytes("png"))).convert("RGBA")
            mask_img = Image.open(io.BytesIO(mask.tobytes("png"))).convert("L")
            if mask_img.size != base_img.size:
                mask_img = mask_img.resize(base_img.size, Image.Resampling.BILINEAR)
            base_img.putalpha(mask_img)
            out = io.BytesIO()
            base_img.save(out, format="PNG")
            return out.getvalue(), "ok"

        extraida = doc.extract_image(xref)
        if extraida:
            ext = (extraida.get("ext") or "").lower()
            raw = extraida.get("image")
            if ext in ("png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff") and raw:
                return raw, "ok"

        pix = pymupdf.Pixmap(doc, xref)
        if pix.colorspace and pix.colorspace.n > 3:
            pix = pymupdf.Pixmap(pymupdf.csRGB, pix)
        return pix.tobytes("png"), "ok"
    except Exception:
        return None, "error"


def rotar_imagen_segun_matriz(raw: bytes, transform, invertir: bool = False) -> bytes:
    if not transform or len(transform) < 4:
        return raw
    a, b = float(transform[0]), float(transform[1])
    if abs(a) < 1e-6 and abs(b) < 1e-6:
        return raw

    ang = math.degrees(math.atan2(b, a))
    if -135.0 <= ang <= -45.0:
        grados_pil = 270 if invertir else 90
    elif 45.0 <= ang <= 135.0:
        grados_pil = 90 if invertir else 270
    elif abs(ang) >= 135.0:
        grados_pil = 180
    else:
        return raw

    try:
        img = Image.open(io.BytesIO(raw))
        if img.mode not in ("RGB", "RGBA", "L", "LA"):
            img = img.convert("RGBA")
        img = img.rotate(grados_pil, expand=True)
        out = io.BytesIO()
        img.save(out, format="PNG")
        return out.getvalue()
    except Exception:
        return raw


def _bezier_puntos(p0, p1, p2, p3, pasos: int = 16) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    for i in range(pasos + 1):
        t = i / pasos
        mt = 1.0 - t
        x = (
            mt**3 * p0[0]
            + 3 * mt**2 * t * p1[0]
            + 3 * mt * t**2 * p2[0]
            + t**3 * p3[0]
        )
        y = (
            mt**3 * p0[1]
            + 3 * mt**2 * t * p1[1]
            + 3 * mt * t**2 * p2[1]
            + t**3 * p3[1]
        )
        pts.append((x, y))
    return pts


def _subtrazos_desde_items(
    items: list, ox: float, oy: float, scale: float
) -> list[tuple[list[tuple[float, float]], bool]]:
    def map_pt(p) -> tuple[float, float]:
        return ((float(p.x) - ox) * scale, (float(p.y) - oy) * scale)

    subtrazos: list[tuple[list[tuple[float, float]], bool]] = []
    actual: list[tuple[float, float]] = []

    def cerrar_actual(cerrado: bool = False):
        nonlocal actual
        if len(actual) >= 2:
            subtrazos.append((actual, cerrado))
        actual = []

    for item in items:
        cmd = item[0]
        if cmd == "l":
            p1, p2 = map_pt(item[1]), map_pt(item[2])
            if not actual or math.hypot(actual[-1][0] - p1[0], actual[-1][1] - p1[1]) > 1.5 * scale:
                cerrar_actual(False)
                actual = [p1, p2]
            else:
                actual.append(p2)
        elif cmd == "c":
            pts = _bezier_puntos(
                map_pt(item[1]), map_pt(item[2]), map_pt(item[3]), map_pt(item[4])
            )
            if not actual or math.hypot(actual[-1][0] - pts[0][0], actual[-1][1] - pts[0][1]) > 1.5 * scale:
                cerrar_actual(False)
                actual = pts
            else:
                actual.extend(pts[1:])
        elif cmd == "re":
            cerrar_actual(False)
            r = item[1]
            pts = [
                ((float(r.x0) - ox) * scale, (float(r.y0) - oy) * scale),
                ((float(r.x1) - ox) * scale, (float(r.y0) - oy) * scale),
                ((float(r.x1) - ox) * scale, (float(r.y1) - oy) * scale),
                ((float(r.x0) - ox) * scale, (float(r.y1) - oy) * scale),
            ]
            subtrazos.append((pts, True))
        elif cmd == "qu":
            cerrar_actual(False)
            q = item[1]
            pts = [map_pt(q.ul), map_pt(q.ur), map_pt(q.lr), map_pt(q.ll)]
            subtrazos.append((pts, True))

    cerrar_actual(False)
    return subtrazos


def renderizar_capa_vectorial(
    complejos: list[dict], pw: float, ph: float
) -> tuple[bytes, float, float, float, float] | None:
    if not complejos:
        return None

    x0 = max(0.0, min(float(d["rect"].x0) for d in complejos) - 4.0)
    y0 = max(0.0, min(float(d["rect"].y0) for d in complejos) - 4.0)
    x1 = min(pw, max(float(d["rect"].x1) for d in complejos) + 4.0)
    y1 = min(ph, max(float(d["rect"].y1) for d in complejos) + 4.0)
    cw, ch = x1 - x0, y1 - y0
    if cw < 2.0 or ch < 2.0:
        return None

    scale = min(2.0, 3200.0 / max(cw, ch, 1.0))
    px_w = max(2, int(math.ceil(cw * scale)))
    px_h = max(2, int(math.ceil(ch * scale)))

    canvas = Image.new("RGBA", (px_w, px_h), (0, 0, 0, 0))
    draw_directo = ImageDraw.Draw(canvas)

    for d in complejos:
        fill_rgba = color_tupla_a_rgba(d.get("fill"), d.get("fill_opacity"))
        stroke_rgba = color_tupla_a_rgba(d.get("color"), d.get("stroke_opacity"))
        if fill_rgba is None and stroke_rgba is None:
            continue

        px_stroke = max(1, int(round(float(d.get("width") or 1.0) * scale)))
        subtrazos = _subtrazos_desde_items(d.get("items") or [], x0, y0, scale)
        if not subtrazos:
            continue

        es_semitransp = (
            (fill_rgba is not None and fill_rgba[3] < 255)
            or (stroke_rgba is not None and stroke_rgba[3] < 255)
        )
        if es_semitransp:
            overlay = Image.new("RGBA", (px_w, px_h), (0, 0, 0, 0))
            dr = ImageDraw.Draw(overlay)
        else:
            overlay = None
            dr = draw_directo

        close_flag = bool(d.get("closePath"))
        for pts, cerrado in subtrazos:
            if fill_rgba is not None and len(pts) >= 3:
                dr.polygon(pts, fill=fill_rgba)
            if stroke_rgba is not None:
                linea_pts = pts + [pts[0]] if (cerrado or close_flag) else pts
                if len(linea_pts) >= 2:
                    dr.line(linea_pts, fill=stroke_rgba, width=px_stroke, joint="curve")

        if overlay is not None:
            canvas = Image.alpha_composite(canvas, overlay)
            draw_directo = ImageDraw.Draw(canvas)

    if canvas.getbbox() is None:
        return None

    out = io.BytesIO()
    canvas.save(out, format="PNG")
    return out.getvalue(), x0, y0, cw, ch


def _agregar_rectangulo(slide, d_rect, fill_rgb, stroke_rgb, stroke_w, pw, ph) -> bool:
    x0 = max(0.0, float(d_rect.x0))
    y0 = max(0.0, float(d_rect.y0))
    x1 = min(pw, float(d_rect.x1))
    y1 = min(ph, float(d_rect.y1))
    w, h = x1 - x0, y1 - y0
    if w < 1.5 or h < 1.5:
        return False
    if fill_rgb is None and stroke_rgb is None:
        return False

    shp = slide.shapes.add_shape(MSO_SHAPE.RECTANGLE, Pt(x0), Pt(y0), Pt(w), Pt(h))
    shp.shadow.inherit = False
    if fill_rgb is not None:
        shp.fill.solid()
        shp.fill.fore_color.rgb = fill_rgb
    else:
        shp.fill.background()
    if stroke_rgb is not None and stroke_w > 0:
        shp.line.color.rgb = stroke_rgb
        shp.line.width = Pt(min(stroke_w, 6.0))
    else:
        shp.line.fill.background()
    return True


def _bbox_de_spans(spans: list[dict], fallback) -> tuple[float, float, float, float]:
    cajas = [s.get("bbox") for s in spans if s.get("bbox")]
    if not cajas:
        return tuple(float(v) for v in fallback)
    return (
        min(float(c[0]) for c in cajas),
        min(float(c[1]) for c in cajas),
        max(float(c[2]) for c in cajas),
        max(float(c[3]) for c in cajas),
    )


def dividir_bloque_texto(bloque: dict) -> list[dict]:
    """Separa etiquetas o columnas adyacentes que PyMuPDF agrupó en un solo bloque."""
    segmentos: list[dict] = []
    fallback_bbox = bloque.get("bbox", (0, 0, 0, 0))

    for linea in bloque.get("lines", []):
        spans = [s for s in linea.get("spans", []) if s.get("text", "")]
        if not spans:
            continue
        d_vec = linea.get("dir", (1.0, 0.0))
        ang = math.degrees(math.atan2(float(d_vec[1]), float(d_vec[0])))
        es_horiz = abs(ang) <= 2.5

        if es_horiz and len(spans) > 1:
            spans_ord = sorted(spans, key=lambda s: float((s.get("bbox") or fallback_bbox)[0]))
            sub_actual = [spans_ord[0]]
            for sp in spans_ord[1:]:
                prev_b = sub_actual[-1].get("bbox") or fallback_bbox
                curr_b = sp.get("bbox") or fallback_bbox
                tam = max(float(sub_actual[-1].get("size") or 10.0), float(sp.get("size") or 10.0))
                hueco = float(curr_b[0]) - float(prev_b[2])
                if hueco > max(20.0, 2.2 * tam):
                    bx = _bbox_de_spans(sub_actual, linea.get("bbox", fallback_bbox))
                    segmentos.append({
                        "bbox": bx,
                        "ang": ang,
                        "size": max(float(s.get("size") or 10.0) for s in sub_actual),
                        "spans": sub_actual,
                    })
                    sub_actual = [sp]
                else:
                    sub_actual.append(sp)
            bx = _bbox_de_spans(sub_actual, linea.get("bbox", fallback_bbox))
            segmentos.append({
                "bbox": bx,
                "ang": ang,
                "size": max(float(s.get("size") or 10.0) for s in sub_actual),
                "spans": sub_actual,
            })
        else:
            bx = _bbox_de_spans(spans, linea.get("bbox", fallback_bbox))
            segmentos.append({
                "bbox": bx,
                "ang": ang,
                "size": max(float(s.get("size") or 10.0) for s in spans),
                "spans": spans,
            })

    if not segmentos:
        return []

    segmentos.sort(key=lambda s: (round(s["bbox"][1], 1), round(s["bbox"][0], 1)))
    grupos: list[dict] = []

    for seg in segmentos:
        sx0, sy0, sx1, sy1 = seg["bbox"]
        sw, sh = max(sx1 - sx0, 1.0), max(sy1 - sy0, 1.0)
        scx, scy = (sx0 + sx1) / 2.0, (sy0 + sy1) / 2.0
        es_horiz = abs(seg["ang"]) <= 2.5

        elegido = None
        for grp in reversed(grupos):
            if abs(seg["ang"] - grp["ang"]) > 4.0:
                continue
            gx0, gy0, gx1, gy1 = grp["bbox"]
            gw = max(gx1 - gx0, 1.0)
            gcx = (gx0 + gx1) / 2.0
            tam_ref = max(seg["size"], grp["max_size"])

            if es_horiz:
                # No unir etiquetas en la misma fila visual (ej. dos burbujas vecinas)
                if abs(scy - grp["last_cy"]) < 0.45 * min(sh, grp["last_h"]):
                    continue
                v_gap = sy0 - gy1
                if v_gap < -0.35 * sh or v_gap > max(10.0, 1.4 * tam_ref):
                    continue
                if sx0 > gx1 + 8.0 or sx1 < gx0 - 8.0:
                    continue
                overlap_x = min(sx1, gx1) - max(sx0, gx0)
                overlap_ratio = overlap_x / max(min(sw, gw), 1.0)
                if overlap_ratio >= 0.30 or abs(sx0 - gx0) <= 18.0 or abs(scx - gcx) <= 14.0:
                    elegido = grp
                    break
            else:
                # Texto rotado/vertical: unir solo si está muy cerca en X y Y
                if abs(scx - gcx) <= max(14.0, 1.6 * tam_ref) and abs(scy - grp["last_cy"]) <= max(40.0, 3.0 * tam_ref):
                    elegido = grp
                    break

        if elegido is None:
            grupos.append({
                "bbox": [sx0, sy0, sx1, sy1],
                "ang": seg["ang"],
                "max_size": seg["size"],
                "last_cy": scy,
                "last_h": sh,
                "lineas": [seg["spans"]],
            })
        else:
            b = elegido["bbox"]
            b[0] = min(b[0], sx0)
            b[1] = min(b[1], sy0)
            b[2] = max(b[2], sx1)
            b[3] = max(b[3], sy1)
            elegido["max_size"] = max(elegido["max_size"], seg["size"])
            elegido["last_cy"] = scy
            elegido["last_h"] = sh
            elegido["lineas"].append(seg["spans"])

    return grupos


def convertir_pdf_a_pptx(
    pdf_path: Path, pptx_path: Path, invertir_rotacion_img: bool = False
) -> str:
    doc = pymupdf.open(str(pdf_path))
    alertas: list[str] = []
    notas: list[str] = []
    resumen = {
        "paginas": len(doc),
        "cajas_texto": 0,
        "imagenes": 0,
        "formas": 0,
        "capas_vec": 0,
    }

    pags_rotadas: list[int] = []
    pags_vectores: list[int] = []
    pags_sin_xref: list[int] = []
    pags_micro: list[int] = []
    pags_error_img: list[int] = []
    total_sin_xref = 0
    total_micro = 0
    total_error_img = 0
    total_fffc = 0
    total_ctrl = 0

    try:
        if len(doc) == 0:
            raise ValueError("El PDF no contiene páginas.")

        es_deck, razon_deck = parece_presentacion(doc)
        notas.append(
            f"Clasificación automática: {'PRESENTACIÓN (PPTX recomendado)' if es_deck else 'DOCUMENTO (DOCX suele ser mejor)'} — {razon_deck}"
        )

        p0 = doc[0].rect
        prs = Presentation()
        prs.slide_width = Pt(p0.width)
        prs.slide_height = Pt(p0.height)
        layout_vacio = prs.slide_layouts[6]

        for idx, page in enumerate(doc):
            progress(idx, len(doc), "Convirtiendo diapositivas")
            num = idx + 1
            print(f"Procesando diapositiva {num}/{len(doc)}...", flush=True)
            rect = page.rect
            pw, ph = float(rect.width), float(rect.height)
            area_pag = max(pw * ph, 1.0)
            slide = prs.slides.add_slide(layout_vacio)

            bg_rgb: RGBColor | None = None
            rects_fondo: list[tuple] = []
            rects_frente: list[tuple] = []
            rects_borde: list[tuple] = []
            vectores_complejos: list[dict] = []

            try:
                drawings = page.get_drawings()
            except Exception:
                drawings = []

            for d in drawings:
                d_rect = d.get("rect")
                items = d.get("items") or []
                if d_rect is None or d_rect.is_empty or not items:
                    continue
                fill_rgb = color_tupla_a_rgb(d.get("fill"))
                stroke_rgb = color_tupla_a_rgb(d.get("color"))
                stroke_w = float(d.get("width") or 0.0)
                area_d = abs(float(d_rect.width) * float(d_rect.height))

                if area_d >= area_pag * 0.85 and fill_rgb is not None:
                    if bg_rgb is None:
                        bg_rgb = fill_rgb
                    continue

                if len(items) == 1 and items[0][0] == "re":
                    if fill_rgb is not None:
                        if area_d >= area_pag * 0.12:
                            rects_fondo.append((d_rect, fill_rgb, stroke_rgb, stroke_w))
                        else:
                            rects_frente.append((d_rect, fill_rgb, stroke_rgb, stroke_w))
                    elif stroke_rgb is not None and stroke_w > 0:
                        rects_borde.append((d_rect, None, stroke_rgb, stroke_w))
                else:
                    vectores_complejos.append(d)

            # Capa 1: Fondo
            if bg_rgb is not None:
                fill = slide.background.fill
                fill.solid()
                fill.fore_color.rgb = bg_rgb

            # Capa 2: Tarjetas/rectángulos rellenos grandes (detrás de imágenes)
            for item_r in rects_fondo:
                if _agregar_rectangulo(slide, *item_r, pw, ph):
                    resumen["formas"] += 1

            # Capa 3: Imágenes originales (respetando transparencia y rotación)
            imgs_grandes = 0
            n_sin_xref_pag = 0
            n_micro_pag = 0
            n_error_pag = 0
            vistas_img: set[tuple] = set()

            try:
                img_infos = page.get_image_info(xrefs=True)
            except Exception:
                img_infos = []

            for info in img_infos:
                bbox = info.get("bbox")
                if not bbox:
                    continue
                x0 = max(0.0, float(bbox[0]))
                y0 = max(0.0, float(bbox[1]))
                x1 = min(pw, float(bbox[2]))
                y1 = min(ph, float(bbox[3]))
                w, h = x1 - x0, y1 - y0
                if w < 1.0 or h < 1.0:
                    continue

                clave = (int(info.get("xref") or 0), round(x0), round(y0), round(x1), round(y1))
                if clave in vistas_img:
                    continue
                vistas_img.add(clave)

                raw, motivo = extraer_bytes_imagen(doc, info, (x0, y0, x1, y1))
                if raw is None:
                    if motivo == "sin_xref":
                        n_sin_xref_pag += 1
                    elif motivo == "micro":
                        n_micro_pag += 1
                    else:
                        n_error_pag += 1
                    continue

                raw = rotar_imagen_segun_matriz(
                    raw, info.get("transform"), invertir=invertir_rotacion_img
                )
                try:
                    slide.shapes.add_picture(
                        io.BytesIO(raw), Pt(x0), Pt(y0), width=Pt(w), height=Pt(h)
                    )
                    resumen["imagenes"] += 1
                    if (w * h) >= area_pag * 0.25:
                        imgs_grandes += 1
                except Exception:
                    n_error_pag += 1

            if n_sin_xref_pag:
                pags_sin_xref.append(num)
                total_sin_xref += n_sin_xref_pag
            if n_micro_pag:
                pags_micro.append(num)
                total_micro += n_micro_pag
            if n_error_pag:
                pags_error_img.append(num)
                total_error_img += n_error_pag

            # Capa 4: Vectores no rectangulares (gráficos/diagramas/conectores) sin texto
            capa_vec = renderizar_capa_vectorial(vectores_complejos, pw, ph)
            if capa_vec is not None:
                png_vec, vx, vy, vw, vh = capa_vec
                slide.shapes.add_picture(
                    io.BytesIO(png_vec), Pt(vx), Pt(vy), width=Pt(vw), height=Pt(vh)
                )
                resumen["capas_vec"] += 1
                pags_vectores.append(num)

            # Capa 5: Píldoras/barras pequeñas y bordes
            for item_r in rects_frente:
                if _agregar_rectangulo(slide, *item_r, pw, ph):
                    resumen["formas"] += 1
            for item_r in rects_borde:
                if _agregar_rectangulo(slide, *item_r, pw, ph):
                    resumen["formas"] += 1

            # Capa 6: Cajas de texto editables (separando etiquetas vecinas y aplicando rotación)
            bloques = page.get_text("dict").get("blocks", [])
            hay_rotado = False
            chars_pag = 0

            for b in bloques:
                if b.get("type") != 0:
                    continue

                for grp in dividir_bloque_texto(b):
                    x0 = max(0.0, float(grp["bbox"][0]))
                    y0 = max(0.0, float(grp["bbox"][1]))
                    x1 = min(pw, float(grp["bbox"][2]))
                    y1 = min(ph, float(grp["bbox"][3]))
                    bw = max(8.0, x1 - x0)
                    bh = max(8.0, y1 - y0)
                    ang_deg = float(grp["ang"])
                    es_rotado = abs(ang_deg) > 2.5
                    lineas_validas = grp["lineas"]

                    if es_rotado:
                        hay_rotado = True

                    if es_rotado and 55.0 <= abs(ang_deg) <= 125.0:
                        cx, cy = (x0 + x1) / 2.0, (y0 + y1) / 2.0
                        tb_w = max(12.0, bh + 8.0)
                        tb_h = max(8.0, bw + 2.0)
                        tb_x = cx - tb_w / 2.0
                        tb_y = cy - tb_h / 2.0
                    elif len(lineas_validas) == 1 and bw < pw * 0.28:
                        # Etiqueta corta (burbujas/leyendas): pequeño margen extra para evitar salto de línea
                        tb_x = max(0.0, x0 - 3.0)
                        tb_y = y0
                        tb_w = max(14.0, min(bw + 10.0, pw - tb_x))
                        tb_h = max(8.0, bh + 2.0)
                    else:
                        tb_x = x0
                        tb_y = y0
                        tb_w = max(12.0, min(bw + 8.0, pw - x0))
                        tb_h = max(8.0, bh + 2.0)

                    tb = slide.shapes.add_textbox(Pt(tb_x), Pt(tb_y), Pt(tb_w), Pt(tb_h))
                    if es_rotado:
                        tb.rotation = ang_deg % 360.0

                    tf = tb.text_frame
                    tf.word_wrap = True
                    tf.margin_left = Pt(0)
                    tf.margin_right = Pt(0)
                    tf.margin_top = Pt(0)
                    tf.margin_bottom = Pt(0)

                    for li, spans in enumerate(lineas_validas):
                        p = tf.paragraphs[0] if li == 0 else tf.add_paragraph()
                        p.space_before = Pt(0)
                        p.space_after = Pt(0)
                        for span in spans:
                            raw_txt = span.get("text", "")
                            if not raw_txt:
                                continue
                            n_fffc = raw_txt.count("\ufffc")
                            total_fffc += n_fffc
                            txt_limpio, n_ctrl = RE_XML_INVALID.subn("", raw_txt)
                            total_ctrl += max(0, n_ctrl - n_fffc)
                            if not txt_limpio:
                                continue
                            chars_pag += len("".join(txt_limpio.split()))
                            run = p.add_run()
                            run.text = txt_limpio
                            fam, f_bold, f_italic = limpiar_fuente(span.get("font", ""))
                            flags = int(span.get("flags") or 0)
                            run.font.name = fam
                            run.font.size = Pt(max(4.0, float(span.get("size") or 10.0)))
                            run.font.bold = bool(flags & 16) or f_bold
                            run.font.italic = bool(flags & 2) or f_italic
                            run.font.color.rgb = color_int_a_rgb(int(span.get("color") or 0))
                    resumen["cajas_texto"] += 1

            if hay_rotado:
                pags_rotadas.append(num)
            if chars_pag < 25 and imgs_grandes >= 1:
                alertas.append(
                    f"Diapositiva {num}: muy poco texto nativo ({chars_pag} caracteres) y foto grande; posible texto incrustado en imagen (requeriría OCR opcional)."
                )

        prs.save(str(pptx_path))
    finally:
        doc.close()

    if pags_error_img:
        alertas.append(
            f"Diapositivas {formatear_rangos(pags_error_img)}: {total_error_img} error(es) real(es) al extraer imágenes con xref; no se rasterizó la página."
        )
    if pags_sin_xref:
        notas.append(
            f"Diapositivas {formatear_rangos(pags_sin_xref)}: {total_sin_xref} trama(s) o patrón(es) sin xref omitidos (probable decoración/mosaico de fondo)."
        )
    if pags_micro:
        notas.append(
            f"Diapositivas {formatear_rangos(pags_micro)}: {total_micro} micro-imagen(es) (<4 pt) omitidas."
        )
    if pags_vectores:
        notas.append(
            f"Diapositivas {formatear_rangos(pags_vectores)}: trazos no rectangulares (gráficos/diagramas/conectores) renderizados como capa PNG transparente sin texto debajo."
        )
    if pags_rotadas:
        alertas.append(
            f"Diapositivas {formatear_rangos(pags_rotadas)}: texto rotado detectado (ángulo aplicado automáticamente); revisar encuadre en PowerPoint."
        )
    if total_fffc or total_ctrl:
        notas.append(
            f"Caracteres limpiados para XML válido: U+FFFC ({total_fffc}), otros controles ({total_ctrl})."
        )

    lineas = [
        f"Archivo origen   : {pdf_path.name}",
        f"Archivo salida   : {pptx_path.name}",
        f"Diapositivas     : {resumen['paginas']}",
        f"Cajas de texto   : {resumen['cajas_texto']}",
        f"Imágenes         : {resumen['imagenes']}",
        f"Formas básicas   : {resumen['formas']}",
        f"Capas vectoriales: {resumen['capas_vec']}",
        "",
        "=== Alertas a revisar ===",
    ]
    if alertas:
        lineas.extend(f"- {a}" for a in alertas)
    else:
        lineas.append("- Sin alertas críticas detectadas.")
    if notas:
        lineas.extend(["", "=== Notas técnicas ==="])
        lineas.extend(f"- {n}" for n in notas)
    return "\n".join(lineas) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Convierte PDF tipo presentación a PPTX editable sin rasterizar diapositivas."
    )
    parser.add_argument("pdf", help="Ruta al archivo PDF.")
    parser.add_argument("salida", nargs="?", help="Ruta opcional del PPTX de salida.")
    parser.add_argument(
        "--invertir-rotacion-img",
        action="store_true",
        help="Invierte 90° ↔ 270° si algún logo rotado aparece boca abajo.",
    )
    args = parser.parse_args()

    pdf_path = Path(args.pdf).expanduser().resolve()
    if not pdf_path.is_file():
        print(f"No se encontró el archivo: {pdf_path}")
        return 1

    pptx_path = (
        Path(args.salida).expanduser().resolve()
        if args.salida
        else pdf_path.with_name(f"{pdf_path.stem}_presentacion.pptx")
    )
    reporte_path = pptx_path.with_name(f"{pptx_path.stem}_reporte.txt")

    reporte = convertir_pdf_a_pptx(
        pdf_path, pptx_path, invertir_rotacion_img=args.invertir_rotacion_img
    )
    reporte_path.write_text(reporte, encoding="utf-8")
    print("\n" + reporte)
    print(f"Reporte guardado en: {reporte_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())