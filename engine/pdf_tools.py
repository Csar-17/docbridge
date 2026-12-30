import argparse
import io
import json
import re
import shutil
import sys
import tempfile
from pathlib import Path

import pymupdf
from runtime import progress, warning


def parsear_rangos(espec: str, total: int) -> list[int]:
    """Convierte '1-3,5,8-10' (1-based) a índices 0-based validados."""
    if not espec.strip() or espec.strip().lower() == "all":
        return list(range(total))
    indices: list[int] = []
    for parte in espec.split(","):
        parte = parte.strip()
        if not re.fullmatch(r"(?:[0-9]+(?:\s*-\s*[0-9]*)?|-[0-9]+)", parte):
            raise ValueError(f"Rango inválido ({parte}). Usa 1-3, 5, 8-10.")
        if "-" in parte:
            a_s, b_s = parte.split("-", 1)
            a = int(a_s.strip()) if a_s.strip() else 1
            b = int(b_s.strip()) if b_s.strip() else total
            if a < 1 or b < 1 or a > total or b > total:
                raise ValueError(f"Rango fuera de límites ({parte}) para PDF de {total} páginas.")
            paso = 1 if a <= b else -1
            for p in range(a, b + paso, paso):
                indices.append(p - 1)
        else:
            p = int(parte)
            if p < 1 or p > total:
                raise ValueError(f"Página fuera de límites ({p}) para PDF de {total} páginas.")
            indices.append(p - 1)
    if not indices:
        raise ValueError("No se seleccionó ninguna página válida.")
    return indices


def guardar_seguro(doc: pymupdf.Document, salida: Path, **kwargs) -> None:
    salida.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(
        dir=str(salida.parent), prefix=".tmp_docbridge_", suffix=".pdf", delete=False
    ) as tmp:
        tmp_path = Path(tmp.name)
    try:
        doc.save(str(tmp_path), **kwargs)
        shutil.move(str(tmp_path), str(salida))
    except Exception:
        if tmp_path.exists():
            tmp_path.unlink(missing_ok=True)
        raise


def cmd_inspect(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    with pymupdf.open(str(pdf_path)) as doc:
        cifrado = bool(doc.needs_pass)
        if cifrado:
            return {
                "ok": True,
                "archivo": str(pdf_path),
                "tamano_bytes": pdf_path.stat().st_size,
                "cifrado": True,
                "paginas": 0,
            }

        total = len(doc)
        horizontales = 0
        escaneadas = 0
        total_chars = 0
        total_imgs = 0
        total_tablas = 0
        muestra_tablas = min(total, 15)

        for idx, page in enumerate(doc):
            pw, ph = float(page.rect.width), float(page.rect.height)
            area = max(pw * ph, 1.0)
            if pw > ph * 1.1:
                horizontales += 1

            chars = len("".join(page.get_text("text").split()))
            total_chars += chars
            imgs = page.get_image_info(xrefs=False)
            total_imgs += len(imgs)
            max_img = max(
                (
                    abs((i["bbox"][2] - i["bbox"][0]) * (i["bbox"][3] - i["bbox"][1])) / area
                    for i in imgs
                    if i.get("bbox")
                ),
                default=0.0,
            )
            if chars < 25 and max_img >= 0.45:
                escaneadas += 1
            if idx < muestra_tablas:
                try:
                    total_tablas += len(page.find_tables().tables)
                except Exception:
                    pass

        orientacion = (
            "horizontal"
            if total and (horizontales / total) >= 0.7
            else ("vertical" if horizontales == 0 else "mixto")
        )
        recomendado = "pptx" if orientacion == "horizontal" else "docx"
        return {
            "ok": True,
            "archivo": str(pdf_path),
            "tamano_bytes": pdf_path.stat().st_size,
            "cifrado": False,
            "paginas": total,
            "horizontales": horizontales,
            "orientacion": orientacion,
            "escaneadas": escaneadas,
            "caracteres": total_chars,
            "imagenes": total_imgs,
            "tablas_muestra": total_tablas,
            "recomendado": recomendado,
            "metadatos": doc.metadata or {},
        }


def cmd_merge(args) -> dict:
    salida = Path(args.salida).expanduser().resolve()
    out = pymupdf.open()
    paginas_total = 0
    try:
        ranges = args.rangos or ["all"] * len(args.archivos)
        if len(ranges) != len(args.archivos):
            raise ValueError("Indica un rango por PDF o deja todos vacíos.")
        for i, ruta in enumerate(args.archivos):
            p = Path(ruta).expanduser().resolve()
            with pymupdf.open(str(p)) as src:
                if src.needs_pass:
                    raise ValueError(f"Desbloquea primero {p.name}.")
                pages = parsear_rangos(ranges[i], len(src))
                if pages != list(range(len(src))):
                    src.select(pages)
                out.insert_pdf(src)
                paginas_total += len(pages)
            progress(i + 1, len(args.archivos), "PDF incorporado", p)
        guardar_seguro(out, salida, garbage=3, deflate=True)
    finally:
        out.close()
    return {
        "ok": True,
        "operacion": "merge",
        "archivos": len(args.archivos),
        "paginas": paginas_total,
        "salida": str(salida),
        "tamano_bytes": salida.stat().st_size,
    }


def cmd_split(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()
    creados: list[str] = []

    with pymupdf.open(str(pdf_path)) as doc:
        indices = parsear_rangos(args.paginas, len(doc))
        size = 1 if args.por_pagina else args.cada
        if size < 0:
            raise ValueError("El número de páginas por bloque debe ser positivo.")
        if size:
            salida.mkdir(parents=True, exist_ok=True)
        step = size or len(indices)
        for start in range(0, len(indices), step):
            group = indices[start:start + step]
            dest = salida
            if size:
                prefix = getattr(args, "prefix", pdf_path.stem)
                dest = salida / f"{prefix}_pag_{group[0] + 1:03d}.pdf"
                if dest.exists():
                    dest = dest.with_stem(f"{dest.stem}_{start + 1}")
            with pymupdf.open() as nuevo:
                for offset, idx in enumerate(group, start + 1):
                    nuevo.insert_pdf(doc, from_page=idx, to_page=idx, final=offset == start + len(group))
                    progress(offset, len(indices), "Extrayendo páginas")
                guardar_seguro(nuevo, dest, garbage=3, deflate=True)
            creados.append(str(dest))

    return {
        "ok": True,
        "operacion": "split",
        "paginas_extraidas": len(indices),
        "salidas": creados,
    }


def cmd_edit(args) -> dict:
    with pymupdf.open(args.pdf) as doc:
        if args.cmd == "clean":
            doc.set_metadata({})
            doc.del_xml_metadata()
        else:
            indices = parsear_rangos(args.paginas, len(doc))
            if args.cmd == "delete":
                removed = set(indices)
                indices = [n for n in range(len(doc)) if n not in removed]
                if not indices:
                    raise ValueError("Debe quedar al menos una página.")
            elif sorted(indices) != list(range(len(doc))):
                raise ValueError("Para reordenar, incluye todas las páginas exactamente una vez.")
            doc.select(indices)
        progress(1, 2, "Guardando el PDF")
        guardar_seguro(doc, Path(args.salida), garbage=4, deflate=True)
    return dict(ok=True, operacion=args.cmd, salida=str(args.salida))


def extract_text(path, output, pages):
    with pymupdf.open(path) as doc, output.open("w", encoding="utf-8") as dest:
        indices = parsear_rangos(pages, len(doc))
        found = False
        for i, idx in enumerate(indices, 1):
            page = doc[idx]
            if output.suffix == ".md":
                dest.write(f"## Página {idx + 1}\n\n")
                blocks = page.get_text("dict", flags=pymupdf.TEXTFLAGS_DICT & ~pymupdf.TEXT_PRESERVE_IMAGES, sort=True)["blocks"]
                for block in blocks:
                    for line in block.get("lines", []):
                        text = "".join(span["text"] for span in line["spans"]).strip()
                        if text:
                            found = True
                            heading = max(span["size"] for span in line["spans"]) >= 16
                            dest.write(("### " if heading else "") + text + "\n")
                    dest.write("\n")
            else:
                text = page.get_text("text", sort=True).strip()
                found |= bool(text)
                dest.write(text + "\n\n")
            progress(i, len(indices), "Extrayendo texto")
        if not found:
            warning("No hay texto seleccionable. Prueba el reconocimiento OCR.")


def cmd_replace(args) -> dict:
    base_path = Path(args.base).expanduser().resolve()
    nuevo_path = Path(args.con).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()

    with pymupdf.open(str(base_path)) as doc, pymupdf.open(str(nuevo_path)) as src:
        idx_dest = args.pagina - 1
        idx_src = args.pagina_origen - 1
        if idx_dest < 0 or idx_dest >= len(doc):
            raise ValueError(f"Página destino {args.pagina} fuera de rango (1..{len(doc)}).")
        if idx_src < 0 or idx_src >= len(src):
            raise ValueError(f"Página origen {args.pagina_origen} fuera de rango (1..{len(src)}).")

        doc.delete_page(idx_dest)
        doc.insert_pdf(src, from_page=idx_src, to_page=idx_src, start_at=idx_dest)
        guardar_seguro(doc, salida, garbage=3, deflate=True)

    return {
        "ok": True,
        "operacion": "replace",
        "pagina_reemplazada": args.pagina,
        "salida": str(salida),
        "tamano_bytes": salida.stat().st_size,
    }


def cmd_rotate(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()
    with pymupdf.open(str(pdf_path)) as doc:
        indices = parsear_rangos(args.paginas, len(doc))
        for i, idx in enumerate(dict.fromkeys(indices)):
            progress(i, len(indices), "Procesando páginas")
            page = doc[idx]
            page.set_rotation((page.rotation + args.grados) % 360)
        guardar_seguro(doc, salida, garbage=3, deflate=True)
    return {
        "ok": True,
        "operacion": "rotate",
        "paginas_rotadas": len(indices),
        "grados": args.grados,
        "salida": str(salida),
    }


def cmd_compress(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()
    antes = pdf_path.stat().st_size
    imgs_recomp = 0

    with pymupdf.open(str(pdf_path)) as doc:
        Image = None
        if args.modo not in ("lossless", "suave"):
            try:
                from PIL import Image
            except ImportError:
                warning("Instala Pillow para recomprimir imágenes. Solo se optimizarán los streams.")
        if Image is not None:
            max_px = args.max_px or (1100 if args.modo == "fuerte" else 1600)
            calidad = args.calidad or (54 if args.modo == "fuerte" else 78)
            if not 1 <= calidad <= 100 or max_px < 1:
                raise ValueError("Calidad o resolución no válida.")
            xrefs_procesados: set[int] = set()

            for i, page in enumerate(doc):
                progress(i, len(doc), "Optimizando imágenes")
                for img_tuple in page.get_images(full=True):
                    xref = int(img_tuple[0])
                    smask = int(img_tuple[1])
                    if xref in xrefs_procesados or smask > 0:
                        continue
                    xrefs_procesados.add(xref)
                    try:
                        info = doc.extract_image(xref)
                        if not info or not info.get("image"):
                            continue
                        raw_orig = info["image"]
                        w_orig = int(info.get("width") or 0)
                        h_orig = int(info.get("height") or 0)
                        if len(raw_orig) < 25_000 and max(w_orig, h_orig) <= max_px:
                            continue

                        im = Image.open(io.BytesIO(raw_orig))
                        if im.mode in ("RGBA", "LA", "P"):
                            continue
                        if im.mode != "RGB":
                            im = im.convert("RGB")
                        if max(im.size) > max_px:
                            im.thumbnail((max_px, max_px), Image.Resampling.LANCZOS)

                        buf = io.BytesIO()
                        im.save(buf, format="JPEG", quality=calidad, optimize=True)
                        nuevo_bytes = buf.getvalue()
                        if len(nuevo_bytes) < len(raw_orig) * 0.92:
                            page.replace_image(xref, stream=nuevo_bytes)
                            imgs_recomp += 1
                    except Exception:
                        continue

        if args.limpiar_meta:
            doc.set_metadata({})
            try:
                doc.del_xml_metadata()
            except Exception:
                pass

        guardar_seguro(doc, salida, garbage=4, deflate=True, clean=True)

    despues = salida.stat().st_size
    ahorro_pct = ((antes - despues) / antes * 100.0) if antes > 0 else 0.0
    return {
        "ok": True,
        "operacion": "compress",
        "modo": args.modo,
        "imagenes_recomp": imgs_recomp,
        "antes_bytes": antes,
        "despues_bytes": despues,
        "ahorro_pct": round(ahorro_pct, 1),
        "salida": str(salida),
    }


def _firma_a_png_transparente(firma_path: Path, umbral: int = 215) -> bytes:
    from PIL import Image, ImageChops
    im = Image.open(firma_path).convert("RGBA")
    mask = im.convert("L").point(lambda value: max(0, min(255, (umbral - value) * 255 / 35)))
    im.putalpha(ImageChops.multiply(im.getchannel("A"), mask))
    bbox = im.getbbox()
    if bbox:
        im = im.crop(bbox)
    out = io.BytesIO()
    im.save(out, format="PNG")
    return out.getvalue()


def cmd_stamp_sign(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    firma_path = Path(args.firma).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()

    from PIL import Image
    if args.quitar_fondo:
        img_bytes = _firma_a_png_transparente(firma_path, umbral=args.umbral)
    else:
        img_bytes = firma_path.read_bytes()

    im = Image.open(io.BytesIO(img_bytes))
    aspect = im.height / max(im.width, 1)

    with pymupdf.open(str(pdf_path)) as doc:
        indices = parsear_rangos(args.paginas, len(doc))
        for i, idx in enumerate(dict.fromkeys(indices)):
            progress(i, len(indices), "Procesando páginas")
            page = doc[idx]
            pw, ph = float(page.rect.width), float(page.rect.height)
            w = pw * float(args.ancho_pct)
            h = w * aspect
            x0 = max(0.0, min(pw - w, pw * float(args.pos_x)))
            y0 = max(0.0, min(ph - h, ph * float(args.pos_y)))
            page.insert_image(
                pymupdf.Rect(x0, y0, x0 + w, y0 + h),
                stream=img_bytes,
                overlay=True,
                keep_proportion=True,
            )
        guardar_seguro(doc, salida, garbage=3, deflate=True)

    return {
        "ok": True,
        "operacion": "stamp-sign",
        "paginas": len(indices),
        "fondo_eliminado": bool(args.quitar_fondo),
        "salida": str(salida),
    }


def cmd_watermark(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()
    with pymupdf.open(str(pdf_path)) as doc:
        indices = parsear_rangos(args.paginas, len(doc))
        for i, idx in enumerate(dict.fromkeys(indices)):
            progress(i, len(indices), "Procesando páginas")
            page = doc[idx]
            r = page.rect
            centro = pymupdf.Point(r.width / 2.0, r.height / 2.0) * page.derotation_matrix
            fs = float(args.tamano)
            tw = pymupdf.get_text_length(args.texto, fontname="helv", fontsize=fs)
            punto = pymupdf.Point(centro.x - tw / 2.0, centro.y + fs / 3.0)
            page.insert_text(
                punto,
                args.texto,
                fontname="helv",
                fontsize=fs,
                color=(0.5, 0.5, 0.5),
                fill_opacity=float(args.opacidad),
                morph=(centro, pymupdf.Matrix(float(args.angulo) + page.rotation)),
                overlay=True,
            )
        guardar_seguro(doc, salida, garbage=3, deflate=True)
    return {"ok": True, "operacion": "watermark", "paginas": len(indices), "salida": str(salida)}


def cmd_page_numbers(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()
    align_map = {"izq": 0, "centro": 1, "der": 2}
    align = align_map[args.posicion]

    with pymupdf.open(str(pdf_path)) as doc:
        total = len(doc)
        for idx, page in enumerate(doc):
            progress(idx, total, "Numerando páginas")
            num = idx + 1
            if num < args.desde:
                continue
            r = page.rect
            margen = 28.0
            rect = pymupdf.Rect(margen, r.height - 12 - 1.6 * args.tamano, r.width - margen, r.height - 10)
            if re.search(r"[{}]", args.formato.replace("{n}", "").replace("{total}", "")):
                raise ValueError("Usa {n} para el número de página y {total} para el total.")
            etiqueta = args.formato.format(n=num, total=total)
            free = page.insert_textbox(
                rect * page.derotation_matrix,
                etiqueta,
                rotate=page.rotation,
                fontname="helv",
                fontsize=float(args.tamano),
                color=(0.25, 0.25, 0.25),
                align=align,
                overlay=True,
            )
            if free < 0:
                raise ValueError(f"La numeración no cabe en la página {num}. Reduce el tamaño o el texto.")
        guardar_seguro(doc, salida, garbage=3, deflate=True)
    return {"ok": True, "operacion": "page-numbers", "paginas": total, "salida": str(salida)}


def cmd_protect(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()
    if not args.password or any(len(s.encode("utf-8")) > 40 for s in (args.password, args.owner_password or "")):
        raise ValueError("Indica una contraseña de 1 a 40 bytes UTF-8.")
    owner_pw = args.owner_password or args.password
    perms = int(
        pymupdf.PDF_PERM_ACCESSIBILITY
        | pymupdf.PDF_PERM_PRINT
        | pymupdf.PDF_PERM_COPY
    )
    with pymupdf.open(str(pdf_path)) as doc:
        guardar_seguro(
            doc,
            salida,
            encryption=pymupdf.PDF_ENCRYPT_AES_256,
            user_pw=args.password,
            owner_pw=owner_pw,
            permissions=perms,
        )
    return {"ok": True, "operacion": "protect", "cifrado": "AES-256", "salida": str(salida)}


def cmd_unlock(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()
    with pymupdf.open(str(pdf_path)) as doc:
        if doc.needs_pass and not doc.authenticate(args.password):
            raise ValueError("Contraseña incorrecta para desbloquear el PDF.")
        guardar_seguro(doc, salida, encryption=pymupdf.PDF_ENCRYPT_NONE, garbage=3, deflate=True)
    return {"ok": True, "operacion": "unlock", "salida": str(salida)}


def cmd_redact(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    salida = Path(args.salida).expanduser().resolve()
    terminos = [t for t in (args.buscar or []) if t.strip()]
    total_zonas = 0

    with pymupdf.open(str(pdf_path)) as doc:
        if not terminos:
            raise ValueError("Especifica al menos un término para censurar.")
        for i, page in enumerate(doc):
            progress(i, len(doc), "Censurando texto")
            for term in terminos:
                for rect in page.search_for(term):
                    page.add_redact_annot(rect, fill=(0, 0, 0))
                    total_zonas += 1
            if total_zonas:
                page.apply_redactions(images=pymupdf.PDF_REDACT_IMAGE_NONE)
        if args.limpiar_meta:
            doc.set_metadata({})
            try:
                doc.del_xml_metadata()
            except Exception:
                pass
        guardar_seguro(doc, salida, garbage=4, deflate=True)

    return {
        "ok": True,
        "operacion": "redact",
        "zonas_eliminadas": total_zonas,
        "metadatos_borrados": bool(args.limpiar_meta),
        "salida": str(salida),
    }


def cmd_to_images(args) -> dict:
    pdf_path = Path(args.pdf).expanduser().resolve()
    carpeta = Path(args.salida).expanduser().resolve()
    carpeta.mkdir(parents=True, exist_ok=True)
    ext = args.formato.lower()
    creadas: list[str] = []

    with pymupdf.open(str(pdf_path)) as doc:
        indices = parsear_rangos(args.paginas, len(doc))
        for idx in indices:
            pix = doc[idx].get_pixmap(dpi=int(args.dpi), alpha=False)
            dest = carpeta / f"{pdf_path.stem}_pag_{idx + 1:03d}.{ext}"
            if ext == "webp":
                pix.pil_save(str(dest), format="WEBP", quality=92)
            elif ext in ("jpg", "jpeg"):
                pix.pil_save(str(dest), format="JPEG", quality=92)
            else:
                pix.save(str(dest))
            creadas.append(str(dest))
    return {"ok": True, "operacion": "to-images", "cantidad": len(creadas), "salidas": creadas}


def cmd_from_images(args) -> dict:
    salida = Path(args.salida).expanduser().resolve()
    from image_ops import images_pdf
    count = images_pdf([Path(img) for img in args.imagenes], salida, vars(args))
    return {
        "ok": True,
        "operacion": "from-images",
        "paginas": count,
        "salida": str(salida),
        "tamano_bytes": salida.stat().st_size,
    }


def construir_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Utilidades PDF 100% offline para DocBridge.")
    parser.add_argument("--json", action="store_true", help="Devuelve resultado en formato JSON.")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("inspect", help="Diagnostica un PDF antes de convertirlo.")
    p.add_argument("pdf")
    p.set_defaults(func=cmd_inspect)

    p = sub.add_parser("merge", help="Une varios PDFs en orden.")
    p.add_argument("-o", "--salida", required=True)
    p.add_argument("archivos", nargs="+")
    p.add_argument("--rangos", action="append")
    p.set_defaults(func=cmd_merge)

    p = sub.add_parser("split", help="Extrae rangos de páginas (ej. 1-3,5,8-10).")
    p.add_argument("pdf")
    p.add_argument("-p", "--paginas", default="all")
    p.add_argument("-o", "--salida", required=True)
    p.add_argument("--por-pagina", action="store_true")
    p.add_argument("--cada", type=int, default=0)
    p.set_defaults(func=cmd_split)

    for operation in ("delete", "reorder", "clean"):
        p = sub.add_parser(operation)
        p.add_argument("pdf")
        if operation != "clean":
            p.add_argument("-p", "--paginas", required=True)
        p.add_argument("-o", "--salida", required=True)
        p.set_defaults(func=cmd_edit)

    p = sub.add_parser("replace", help="Reemplaza una hoja puntual por la de otro PDF.")
    p.add_argument("base")
    p.add_argument("--pagina", type=int, required=True)
    p.add_argument("--con", required=True)
    p.add_argument("--pagina-origen", type=int, default=1)
    p.add_argument("-o", "--salida", required=True)
    p.set_defaults(func=cmd_replace)

    p = sub.add_parser("rotate", help="Rota páginas en múltiplos de 90 grados.")
    p.add_argument("pdf")
    p.add_argument("--grados", type=int, choices=(90, 180, 270), required=True)
    p.add_argument("-p", "--paginas", default="all")
    p.add_argument("-o", "--salida", required=True)
    p.set_defaults(func=cmd_rotate)

    p = sub.add_parser("compress", help="Comprime PDF sin rasterizar texto.")
    p.add_argument("pdf")
    p.add_argument("-o", "--salida", required=True)
    p.add_argument("--modo", choices=("lossless", "balanced", "suave", "equilibrado", "fuerte"), default="balanced")
    p.add_argument("--max-px", type=int)
    p.add_argument("--calidad", type=int)
    p.add_argument("--limpiar-meta", action="store_true")
    p.set_defaults(func=cmd_compress)

    p = sub.add_parser("stamp-sign", help="Estampa una firma PNG (quitando fondo blanco si quieres).")
    p.add_argument("pdf")
    p.add_argument("--firma", required=True)
    p.add_argument("-p", "--paginas", default="1")
    p.add_argument("--pos-x", type=float, default=0.68)
    p.add_argument("--pos-y", type=float, default=0.80)
    p.add_argument("--ancho-pct", type=float, default=0.22)
    p.add_argument("--quitar-fondo", action="store_true")
    p.add_argument("--umbral", type=int, default=215)
    p.add_argument("-o", "--salida", required=True)
    p.set_defaults(func=cmd_stamp_sign)

    p = sub.add_parser("watermark", help="Añade marca de agua vectorial.")
    p.add_argument("pdf")
    p.add_argument("--texto", required=True)
    p.add_argument("-p", "--paginas", default="all")
    p.add_argument("--tamano", type=float, default=44.0)
    p.add_argument("--angulo", type=float, default=45.0)
    p.add_argument("--opacidad", type=float, default=0.22)
    p.add_argument("-o", "--salida", required=True)
    p.set_defaults(func=cmd_watermark)

    p = sub.add_parser("page-numbers", help="Numera páginas del PDF.")
    p.add_argument("pdf")
    p.add_argument("-o", "--salida", required=True)
    p.add_argument("--posicion", choices=("izq", "centro", "der"), default="der")
    p.add_argument("--formato", default="{n} / {total}")
    p.add_argument("--desde", type=int, default=1)
    p.add_argument("--tamano", type=float, default=9.5)
    p.set_defaults(func=cmd_page_numbers)

    p = sub.add_parser("protect", help="Cifra un PDF con AES-256.")
    p.add_argument("pdf")
    p.add_argument("--password", required=True)
    p.add_argument("--owner-password")
    p.add_argument("-o", "--salida", required=True)
    p.set_defaults(func=cmd_protect)

    p = sub.add_parser("unlock", help="Quita la clave de un PDF conociendo su contraseña.")
    p.add_argument("pdf")
    p.add_argument("--password", required=True)
    p.add_argument("-o", "--salida", required=True)
    p.set_defaults(func=cmd_unlock)

    p = sub.add_parser("redact", help="Censura real: borra el texto subyacente del PDF.")
    p.add_argument("pdf")
    p.add_argument("--buscar", action="append", required=True)
    p.add_argument("--limpiar-meta", action="store_true")
    p.add_argument("-o", "--salida", required=True)
    p.set_defaults(func=cmd_redact)

    p = sub.add_parser("to-images", help="Exporta páginas del PDF a PNG o JPG.")
    p.add_argument("pdf")
    p.add_argument("-o", "--salida", required=True)
    p.add_argument("-p", "--paginas", default="all")
    p.add_argument("--formato", choices=("png", "jpg", "webp"), default="png")
    p.add_argument("--dpi", type=int, default=150)
    p.set_defaults(func=cmd_to_images)

    p = sub.add_parser("from-images", help="Combina imágenes PNG/JPG en un solo PDF.")
    p.add_argument("-o", "--salida", required=True)
    p.add_argument("imagenes", nargs="+")
    p.add_argument("--paper", default="auto")
    p.add_argument("--orientation", default="auto")
    p.add_argument("--margin", type=float, default=0)
    p.set_defaults(func=cmd_from_images)

    return parser


def main() -> int:
    parser = construir_parser()
    args = parser.parse_args()
    try:
        res = args.func(args)
    except Exception as exc:
        err = {"ok": False, "error": str(exc)}
        print(json.dumps(err, ensure_ascii=False) if args.json else f"Error: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(res, ensure_ascii=False))
    else:
        print(json.dumps(res, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
