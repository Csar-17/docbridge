"""Descubrimiento local. El arranque no importa los motores de conversión."""
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import sys

import office_a_pdf

IMAGES = ("png", "jpg", "webp", "tiff", "bmp")
SHEETS = ("xlsx", "ods")
TABLES = ("csv", "tsv", "json")
TEXT = ("md", "txt", "html")
PDF_TOOLS = ("merge", "split", "replace", "rotate", "reorder", "delete", "compress",
             "protect", "unlock", "clean", "watermark", "page-numbers", "redact")
ALIASES = {"jpeg": "jpg", "tif": "tiff", "htm": "html", "markdown": "md"}


def fmt(path):
    ext = Path(path).suffix.lower()[1:]
    return ALIASES.get(ext, ext)


def modules():
    names = ("pymupdf", "pdf2docx", "docx", "pptx", "openpyxl", "PIL", "win32com", "pytesseract")
    return {name: importlib.util.find_spec(name) is not None for name in names}


def executable(name, folder):
    found = shutil.which(name)
    if found:
        return found
    for root in ("ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"):
        if os.getenv(root):
            path = Path(os.environ[root]) / folder / (name + ".exe")
            if path.is_file():
                return str(path)
    return None


def ocr_languages(binary):
    if not binary:
        return []
    try:
        result = subprocess.run([binary, "--list-langs"], capture_output=True, timeout=6,
                                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if result.returncode:
            return []
        langs = (result.stdout + b"\n" + result.stderr).decode(errors="replace").splitlines()
        supported = [code for code in ("spa", "eng") if code in langs]
        return supported + (["spa+eng"] if len(supported) == 2 else [])
    except (OSError, subprocess.TimeoutExpired):
        return []


def operations(m, office, pandoc, languages):
    routes = {}

    def add(source, *targets):
        routes.setdefault(source, []).extend(t for t in targets if t not in routes[source])

    pdf, pil = m["pymupdf"], m["PIL"]
    if pdf:
        add("pdf", "txt", "md", "png")
        if pil:
            add("pdf", "jpg", "webp")
            if m["pptx"]:
                add("pdf", "pptx")
        if m["docx"] and m["pdf2docx"]:
            add("pdf", "docx")
        if m["openpyxl"]:
            add("pdf", "xlsx")
        if languages:
            add("pdf", "ocr")
    if pil:
        for ext in IMAGES:
            add(ext, *IMAGES[:4])
            if pdf:
                add(ext, "pdf")
            if languages:
                add(ext, "ocr")
    for ext in TEXT:
        if m["docx"]:
            add(ext, "docx")
        if pdf:
            add(ext, "pdf")
    if m["docx"]:
        add("docx", "txt", "md", "html")
        if pdf:
            add("docx", "pdf")
    if m["pptx"]:
        add("pptx", "txt")
    for ext in TABLES:
        add(ext, *(t for t in TABLES if t != ext), "md")
        if m["openpyxl"]:
            add(ext, "xlsx")
    for ext in SHEETS:
        if ext == "ods" or m["openpyxl"]:
            add(ext, *TABLES, "md")
            if pdf:
                add(ext, "pdf")
    for exts, app in ((office_a_pdf.EXT_WORD, "word"), (office_a_pdf.EXT_PPT, "powerpoint"),
                      (office_a_pdf.EXT_EXCEL, "excel")):
        backend = office["libreoffice"] or (office["pywin32"] and office["office_com"][app])
        for suffix in sorted(exts):
            ext = suffix[1:]
            if backend:
                add(ext, "pdf")
                if ext == "pptx" and pdf:
                    add(ext, "png")
                    if pil:
                        add(ext, "jpg", "webp")
            if ext in ("odt", "rtf") and (backend or pandoc):
                add(ext, "docx", "txt")
    tools = list(PDF_TOOLS) if pdf else []
    if pdf and pil:
        tools.extend(["stamp-sign", "from-images"])
    return routes, tools


def discover(*, check_ocr=True):
    m = modules()
    office = office_a_pdf.detectar_motores()
    tesseract = executable("tesseract", "Tesseract-OCR") if check_ocr else None
    pandoc = executable("pandoc", "Pandoc")
    languages = ocr_languages(tesseract)
    webp = False
    if m["PIL"]:
        try:
            from PIL import features
            webp = features.check("webp")
        except (ImportError, OSError):
            m["PIL"] = False
    routes, tools = operations(m, office, pandoc, languages)
    if not webp:
        routes.pop("webp", None)
        for targets in routes.values():
            if "webp" in targets:
                targets.remove("webp")
    return dict(ok=True, python=sys.executable, python_version=sys.version.split()[0],
                modulos=m, office=office, tesseract=tesseract, pandoc=pandoc,
                languages=languages, conversions=routes, pdf_tools=tools,
                listo_pdf_core=m["pymupdf"] and m["PIL"],
                **{"listo_" + ext: ext in routes.get("pdf", []) for ext in ("docx", "pptx", "xlsx")})
