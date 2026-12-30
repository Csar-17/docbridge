"""Entrada de trabajos JSON y publicación no destructiva de todos los resultados."""
from argparse import Namespace
import contextlib
import json
from pathlib import Path
import sys
import traceback

import capabilities
from capabilities import fmt, IMAGES, SHEETS, TABLES
import runtime


def inspect(path):
    ext = fmt(path)
    result = dict(path=str(path), format=ext, bytes=path.stat().st_size)
    try:
        if ext == "pdf":
            import pymupdf
            with pymupdf.open(path) as doc:
                result["encrypted"] = bool(doc.needs_pass)
                if not doc.needs_pass:
                    result["pages"] = len(doc)
                    sample = [doc[i].rect for i in range(min(10, len(doc)))]
                    horizontal = sum(r.width > r.height * 1.1 for r in sample)
                    result["recommended"] = "pptx" if horizontal >= len(sample) * .7 else "docx"
        if ext in SHEETS:
            from data_ops import sheet_names
            result["sheets"] = sheet_names(path)
    except Exception as exc:
        result["error"] = f"No se pudo inspeccionar el archivo. {exc}"
    return result


def pdf_tool(op, inputs, output, options):
    import pdf_tools
    o = options
    pages = o.get("pages", "") or "all"
    if op in ("delete", "reorder") and pages == "all":
        raise ValueError("Especifica las páginas que deseas borrar o reordenar.")
    if op == "rotate" and o.get("degrees", 90) not in (90, 180, 270):
        raise ValueError("La rotación debe ser de 90, 180 o 270 grados.")
    if op == "compress" and o.get("profile", "equilibrado") not in ("suave", "equilibrado", "fuerte"):
        raise ValueError("Selecciona un perfil de compresión válido.")
    if op == "watermark" and (not o.get("text", "").strip() or not 0 <= o.get("opacity", .22) <= 1):
        raise ValueError("Revisa el texto y la opacidad de la marca de agua.")
    if op in ("stamp-sign", "replace") and not Path(o.get("extra", "")).is_file():
        raise ValueError("Selecciona el archivo adicional.")
    if op in ("unlock", "protect") and not o.get("password"):
        raise ValueError("Escribe la contraseña del PDF.")
    args = Namespace(
        cmd=op, pdf=inputs[0], base=inputs[0], archivos=inputs, salida=str(output),
        rangos=o.get("ranges"), paginas=pages, cada=int(o.get("every", 0)), por_pagina=False,
        grados=o.get("degrees", 90), modo=o.get("profile", "equilibrado"), max_px=o.get("max_px"),
        calidad=o.get("compression_quality"), limpiar_meta=o.get("clean", False),
        password=o.get("password"), owner_password=o.get("owner_password"),
        texto=o.get("text"), opacidad=o.get("opacity", .22), angulo=o.get("angle", 45),
        tamano=o.get("size", 44 if op == "watermark" else 10),
        posicion=o.get("position", "der"), formato=o.get("template", "{n} / {total}"),
        desde=o.get("start", 1), buscar=o.get("terms"), firma=o.get("extra"),
        pos_x=o.get("x", .68), pos_y=o.get("y", .8), ancho_pct=o.get("width", .22),
        quitar_fondo=o.get("transparent", True), umbral=o.get("threshold", 215),
        con=o.get("extra"), pagina=o.get("page", 1), pagina_origen=o.get("source_page", 1),
    )
    if op == "split" and args.cada:
        args.salida = str(output.parent)
        args.prefix = output.stem
    handler = pdf_tools.cmd_edit if op in ("delete", "reorder", "clean") else getattr(
        pdf_tools, "cmd_" + op.replace("-", "_"))
    result = handler(args)
    if op == "redact" and not result["zonas_eliminadas"]:
        runtime.warning("No se encontró texto coincidente. Comprueba si el PDF es un escaneo.")
    if op == "compress" and result["ahorro_pct"] <= 0:
        runtime.warning("El PDF ya estaba optimizado. La copia no ocupa menos espacio.")
    return [Path(p) for p in result.get("salidas", [output])]


def convert(inputs, output, target, options, caps):
    path = inputs[0]
    source = fmt(path)
    if target == "ocr":
        from image_ops import ocr
        ocr(path, output, options, caps)
    elif source in IMAGES:
        import image_ops
        if target == "pdf":
            image_ops.images_pdf(inputs, output, options)
        else:
            image_ops.convert(path, output, options)
    elif source == "pdf":
        if target in IMAGES:
            from image_ops import render
            return render(path, output, options)
        if target in ("txt", "md"):
            from pdf_tools import extract_text
            extract_text(path, output, options.get("pages", ""))
        else:
            import docbridge_engine as cli
            args = Namespace(pdf=path, salida=output, una_hoja=options.get("single_sheet", False),
                             con_tablas_stream=options.get("stream_tables", False),
                             sin_limpiar_vinetas=options.get("keep_bullets", False),
                             invertir_rotacion_img=options.get("invert", False))
            result = getattr(cli, "cmd_pdf_to_" + target)(args)
            return [output, Path(result["reporte_path"])]
    elif source in TABLES or (source in SHEETS and (
            target != "pdf" or options.get("sheet") or
            (options.get("backend", "auto") in ("auto", "python") and caps["modulos"]["pymupdf"]
             and (source == "ods" or caps["modulos"]["openpyxl"])))):
        import data_ops
        if target == "pdf":
            runtime.warning("PDF tabular de los valores guardados. Para conservar el diseño completo usa Office o LibreOffice sin seleccionar hoja.")
        return data_ops.convert(path, output, options)
    else:
        import office_ops
        if source == "pptx" and target in IMAGES:
            from image_ops import render
            intermediate = output.parent / "slides.pdf"
            office_ops.convert(path, intermediate, options, caps)
            return render(intermediate, output, options)
        office_ops.convert(path, output, options, caps)
    return [output]


def execute(request, caps=None):
    inputs = [Path(p).expanduser().resolve() for p in request["inputs"]]
    if not inputs:
        raise ValueError("Selecciona al menos un archivo.")
    op = request.get("operation", "convert")
    target = request.get("target", "") if op == "convert" else "pdf"
    options = request.get("options", {})
    source = inputs[0]
    if op not in ("merge", "from-images") and len(inputs) != 1:
        raise ValueError("Para esta operación envía un trabajo por archivo.")
    runtime.progress(0, 1, "Comprobando archivos")
    caps = caps or capabilities.discover(check_ocr=target == "ocr")
    for path in inputs:
        if not path.is_file():
            raise FileNotFoundError(f"No se encontró {path.name}.")
        ext = fmt(path)
        if op == "convert":
            allowed = target in caps["conversions"].get(ext, [])
        else:
            allowed = op in caps["pdf_tools"] and (ext in IMAGES if op == "from-images" else ext == "pdf")
        if not allowed:
            if target == "ocr":
                raise ValueError("Instala Tesseract con los idiomas spa o eng y vuelve a detectar el motor.")
            if ext in ("pptx", "odt", "rtf", "doc", "xls", "ppt", "odp"):
                raise ValueError("Conversión no disponible. Revisa LibreOffice, Microsoft Office con pywin32 y los extras de Python.")
            raise ValueError(f"No está disponible {ext} → {target} ({op}). Revisa las dependencias en Motor y diagnóstico.")
        if ext == "pdf" and op != "unlock":
            import pymupdf
            with pymupdf.open(path) as doc:
                if doc.needs_pass:
                    raise ValueError("El PDF está protegido. Usa Desbloquear con su contraseña actual.")
    folder = Path(request.get("output_dir") or source.parent).expanduser().resolve()
    suffix = "txt" if target == "ocr" else target
    stem = request.get("name") or source.stem + "_conv"
    if any(c in stem for c in '<>:"/\\|?*') or stem in (".", ".."):
        raise ValueError("Usa un nombre de salida sin rutas ni caracteres especiales.")
    before = sum(p.stat().st_size for p in inputs)
    with runtime.stage(folder) as tmp:
        output = Path(tmp) / f"{stem}.{suffix}"
        if op in ("from-images", "convert"):
            files = convert(inputs, output, target, options, caps)
        else:
            files = pdf_tool(op, inputs, output, options)
        if not files or not all(p.is_file() for p in files):
            raise RuntimeError("El motor no generó todos los archivos esperados.")
        runtime.progress(99, 100, "Guardando resultados")
        results = []
        for file in files:
            dest = runtime.publish(file, folder)
            results.append(dest)
            runtime.emit("FileDone", input=str(source), output=str(dest), bytes_before=before,
                         bytes_after=dest.stat().st_size)
    return results


def run():
    stream = sys.stdout
    runtime.start(stream, "")
    try:
        with contextlib.redirect_stdout(sys.stderr):
            request = json.loads(sys.stdin.buffer.readline().decode("utf-8-sig"))
            path = request["inputs"][0]
            runtime.start(stream, path)
            execute(request)
        runtime.emit("Progress", percent=100, current_file=str(path), message="Completado")
        runtime.emit("Done")
        return 0
    except Exception as exc:
        msg = "No se pudo procesar el archivo. Comprueba el formato y que no esté dañado."
        if isinstance(exc, (ValueError, RuntimeError, FileNotFoundError, InterruptedError)):
            msg = str(exc)
        if isinstance(exc, PermissionError):
            msg = "No hay permiso para leer o guardar. Cierra el archivo o elige otra carpeta."
        if isinstance(exc, ImportError):
            msg = "Falta una dependencia de Python. Revisa Motor y diagnóstico."
        runtime.emit("Error", message=msg, detail=traceback.format_exc())
        return 1
