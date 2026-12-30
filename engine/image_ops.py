"""Conversión y OCR por página, sin cargar un lote completo en memoria."""
import subprocess

from runtime import progress


def convert(path, output, options):
    from PIL import Image, ImageOps
    width = int(options.get("max_width", 0))
    quality = int(options.get("quality", 88))
    if width < 0 or not 1 <= quality <= 100:
        raise ValueError("Revisa el ancho máximo y la calidad (1 a 100).")
    with Image.open(path) as src:
        image = ImageOps.exif_transpose(src)
        progress(1, 3, "Orientación corregida")
        if width and image.width > width:
            image.thumbnail((width, image.height), Image.Resampling.LANCZOS)
        if output.suffix == ".jpg":
            if image.has_transparency_data:
                rgba = image.convert("RGBA")
                image = Image.new("RGB", rgba.size, "white")
                image.paste(rgba, mask=rgba.getchannel("A"))
            else:
                image = image.convert("RGB")
        elif image.mode not in ("RGB", "RGBA", "L", "1"):
            image = image.convert("RGBA")
        keep = not options.get("strip_exif", True)
        exif = image.getexif().tobytes() if keep else b""
        image.info.clear()
        progress(2, 3, "Codificando imagen")
        image.save(output, quality=quality, **({"exif": exif} if exif else {}))


def images_pdf(paths, output, options):
    import pymupdf
    from PIL import Image, ImageOps, ImageSequence
    import io
    paper = options.get("paper", "auto")
    orientation = options.get("orientation", "auto")
    margin = float(options.get("margin", 0)) * 72 / 25.4
    if paper not in ("auto", "a4", "letter") or orientation not in ("auto", "portrait", "landscape"):
        raise ValueError("Tamaño de página u orientación no admitidos.")
    with pymupdf.open() as doc:
        for index, path in enumerate(paths):
            with Image.open(path) as src:
                for frame in ImageSequence.Iterator(src):
                    im = ImageOps.exif_transpose(frame)
                    if paper == "auto":
                        w, h = im.width * .75 + 2 * margin, im.height * .75 + 2 * margin
                    else:
                        w, h = pymupdf.paper_size(paper)
                    landscape = im.width > im.height if orientation == "auto" else orientation == "landscape"
                    if landscape != (w > h):
                        w, h = h, w
                    if not 0 <= margin < min(w, h) / 2:
                        raise ValueError("El margen no deja espacio para la imagen.")
                    page = doc.new_page(width=w, height=h)
                    box = pymupdf.Rect(margin, margin, w - margin, h - margin)
                    if src.format == "JPEG" and src.getexif().get(274, 1) == 1:
                        page.insert_image(box, filename=str(path))
                    else:
                        buf = io.BytesIO()
                        im.convert("RGBA" if im.has_transparency_data else "RGB").save(buf, "PNG")
                        page.insert_image(box, stream=buf.getvalue())
            progress(index + 1, len(paths), "Imagen incorporada", path)
        doc.save(output, garbage=3, deflate=True)
        return len(doc)


def render(path, output, options):
    import pymupdf
    from pdf_tools import parsear_rangos
    dpi = int(options.get("dpi", 150))
    if dpi not in (100, 150, 200, 300):
        raise ValueError("Elige 100, 150, 200 o 300 DPI.")
    results = []
    used = set()
    with pymupdf.open(path) as doc:
        pages = parsear_rangos(options.get("pages", ""), len(doc))
        for i, n in enumerate(pages):
            pix = doc[n].get_pixmap(dpi=dpi, alpha=False)
            dest = output.with_stem(f"{output.stem}_p{n + 1:03}")
            if dest in used:
                dest = dest.with_stem(f"{dest.stem}_{i + 1}")
            used.add(dest)
            if output.suffix == ".png":
                pix.save(str(dest))
            else:
                pix.pil_save(str(dest), format="WEBP" if output.suffix == ".webp" else "JPEG",
                             quality=int(options.get("quality", 92)))
            del pix
            results.append(dest)
            progress(i + 1, len(pages), "Página exportada")
    return results


def ocr(path, output, options, caps):
    lang = options.get("language", "spa")
    if lang not in caps["languages"]:
        raise ValueError(f"Instala Tesseract y los datos de idioma para {lang}.")
    tmp = output.parent / "ocr.png"
    with output.open("w", encoding="utf-8") as out:
        def recognize(i, total):
            result = subprocess.run([caps["tesseract"], str(tmp), "stdout", "-l", lang],
                                    capture_output=True, timeout=180,
                                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            if result.returncode:
                raise RuntimeError("Tesseract no pudo leer la página. " + result.stderr.decode(errors="replace"))
            out.write(result.stdout.decode("utf-8") + "\n")
            progress(i, total, "Texto reconocido")

        if path.suffix.lower() == ".pdf":
            import pymupdf
            from pdf_tools import parsear_rangos
            with pymupdf.open(path) as doc:
                pages = parsear_rangos(options.get("pages", ""), len(doc))
                for i, n in enumerate(pages, 1):
                    doc[n].get_pixmap(dpi=250, colorspace=pymupdf.csGRAY).save(str(tmp))
                    recognize(i, len(pages))
        else:
            from PIL import Image, ImageOps, ImageSequence
            with Image.open(path) as src:
                for i, frame in enumerate(ImageSequence.Iterator(src), 1):
                    ImageOps.exif_transpose(frame).convert("RGB").save(tmp)
                    recognize(i, getattr(src, "n_frames", 1))
