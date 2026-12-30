"""Exportación de documentos. Solo se renderiza HTML generado localmente."""
from html import escape
from html.parser import HTMLParser
import re
import subprocess

from capabilities import fmt
from runtime import progress, warning
import office_a_pdf


class ReadHTML(HTMLParser):
    def __init__(self):
        super().__init__()
        self.blocks = []
        self.tag = "p"
        self.hidden = 0
        self.text = []

    def flush(self):
        value = " ".join("".join(self.text).split())
        if value:
            self.blocks.append((self.tag, value))
        self.text.clear()

    def handle_starttag(self, tag, attrs):
        if tag in ("script", "style", "head"):
            self.hidden += 1
        if tag in ("p", "h1", "h2", "h3", "li", "br", "div", "tr"):
            self.flush()
            self.tag = tag if tag in ("h1", "h2", "h3", "li") else "p"
        if tag in ("td", "th"):
            self.text.append("  ")

    def handle_endtag(self, tag):
        if tag in ("script", "style", "head"):
            self.hidden = max(0, self.hidden - 1)
        if tag in ("p", "h1", "h2", "h3", "li", "div", "tr"):
            self.flush()
            self.tag = "p"

    def handle_data(self, data):
        if not self.hidden:
            self.text.append(data)


def blocks(path):
    ext = fmt(path)
    if ext == "docx":
        from docx import Document
        from docx.table import Table
        for obj in Document(path).iter_inner_content():
            if isinstance(obj, Table):
                for row in obj.rows:
                    yield "p", " | ".join(c.text for c in row.cells)
            else:
                style = obj.style.name if obj.style else ""
                tag = {"Title": "h1", "Heading 1": "h1", "Heading 2": "h2",
                       "Heading 3": "h3", "List Bullet": "li"}.get(style, "p")
                yield tag, obj.text
    elif ext == "html":
        parser = ReadHTML()
        parser.feed(path.read_text(encoding="utf-8-sig"))
        parser.close()
        parser.flush()
        yield from parser.blocks
    else:
        with path.open(encoding="utf-8-sig") as f:
            for line in f:
                tag, text = "p", line.rstrip("\r\n")
                if ext == "md":
                    match = re.match(r"^(#{1,6}|[-*+])\s+(.*)", text)
                    if match:
                        prefix, text = match.groups()
                        tag = "h" + str(min(len(prefix), 3)) if prefix.startswith("#") else "li"
                    text = re.sub(r"\*\*(.+?)\*\*", r"\1", text)
                    text = re.sub(r"!?\[([^]]*)\]\([^)]+\)", r"\1", text)
                yield tag, text


def html(blocks):
    for tag, text in blocks:
        if tag == "li":
            tag, text = "p", "• " + text
        yield f"<{tag}>{escape(text).replace(chr(10), '<br>')}</{tag}>\n"


def render_pdf(fragments, output, landscape=False):
    import pymupdf as pdf
    box = pdf.Rect(0, 0, 842, 595) if landscape else pdf.Rect(0, 0, 595, 842)
    region = box + (38, 38, -38, -38)
    css = """body{font-family:sans-serif;font-size:11pt} h1,h2,h3{color:#153e55}
        table{border-collapse:collapse;font-size:9pt} th{background:#214761;color:white}
        th,td{border:1px solid #bacad3;padding:3pt}"""
    writer = pdf.DocumentWriter(str(output))
    try:
        for fragment in fragments:
            story = pdf.Story(html=fragment or "<p> </p>", user_css=css)
            more = True
            while more:
                more, filled = story.place(region)
                if more and pdf.Rect(filled).is_empty:
                    raise ValueError("Una tabla no cabe en la página. Reduce el ancho del contenido.")
                device = writer.begin_page(box)
                story.draw(device)
                writer.end_page()
    finally:
        writer.close()


def text_document(path, output):
    target = fmt(output)
    parts = blocks(path)
    if target == "docx":
        from docx import Document
        doc = Document()
        for tag, text in parts:
            if tag.startswith("h"):
                doc.add_heading(text, int(tag[1]))
            else:
                doc.add_paragraph(text, style="List Bullet" if tag == "li" else None)
        progress(2, 3, "Guardando el documento")
        doc.save(output)
    elif target == "pdf":
        fragment = "".join(html(parts))
        progress(1, 2, "Componiendo páginas")
        render_pdf([fragment], output)
    else:
        with output.open("w", encoding="utf-8") as dest:
            if target == "html":
                dest.write('<!doctype html><html lang="es"><meta charset="utf-8"><body>\n')
                dest.writelines(html(parts))
                dest.write("</body></html>")
            else:
                for tag, text in parts:
                    prefix = {"h1": "# ", "h2": "## ", "h3": "### ", "li": "- "}
                    dest.write((prefix.get(tag, "") if target == "md" else "") + text)
                    dest.write("\n\n" if target == "md" else "\n")


def slides(path, output):
    from pptx import Presentation
    deck = Presentation(path)

    def texts(shapes):
        for shape in shapes:
            if shape.has_text_frame:
                yield shape.text
            if shape.has_table:
                for row in shape.table.rows:
                    yield "\t".join(cell.text for cell in row.cells)
            if hasattr(shape, "shapes"):
                yield from texts(shape.shapes)

    with output.open("w", encoding="utf-8") as dest:
        for i, slide in enumerate(deck.slides, 1):
            dest.write(f"Diapositiva {i}\n" + "\n".join(texts(slide.shapes)) + "\n")
            notes = slide.notes_slide.notes_text_frame if slide.has_notes_slide else None
            if notes and notes.text:
                dest.write("Notas\n" + notes.text + "\n")
            dest.write("\n")
            progress(i, len(deck.slides), "Leyendo diapositivas")


def convert(path, output, options, caps):
    source, target = fmt(path), fmt(output)
    if source == "pptx" and target == "txt":
        return slides(path, output)
    if source in ("md", "txt", "html") or (source == "docx" and target != "pdf"):
        return text_document(path, output)
    backend = options.get("backend", "auto")
    if backend not in ("auto", "office", "libreoffice", "python"):
        raise ValueError("Motor de Office desconocido.")
    if backend != "python":
        try:
            progress(1, 10, "Exportando con el motor de Office")
            info = office_a_pdf.convertir_office_a_pdf(path, output, backend)
            for message in info["advertencias"]:
                warning(message)
            return
        except (OSError, RuntimeError) as exc:
            if backend != "auto":
                raise
            if source in ("odt", "rtf") and target in ("txt", "docx") and caps["pandoc"]:
                result = subprocess.run([caps["pandoc"], "--sandbox", "-f", source, "-t",
                                         "plain" if target == "txt" else target, "-o", str(output), str(path)],
                                        capture_output=True, timeout=120,
                                        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
                if result.returncode:
                    raise RuntimeError("Pandoc no pudo leer el documento. Instala LibreOffice.") from exc
                return
            if source != "docx" or not caps["modulos"]["docx"] or not caps["modulos"]["pymupdf"]:
                raise
            warning(str(exc))
    if source != "docx":
        raise ValueError("Elige Office o LibreOffice para renderizar este formato.")
    warning("Exportación básica de texto y tablas. Para conservar el diseño usa Word o LibreOffice.")
    text_document(path, output)
