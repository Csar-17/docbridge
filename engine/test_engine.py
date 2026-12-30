import contextlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

import capabilities
import jobs
import runtime

CLI = Path(__file__).with_name("docbridge_engine.py")
CAPS = capabilities.discover()
MODULES = CAPS["modulos"]


class EngineTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.dest = self.root / "salida con ñ"
        self.stream = io.StringIO()
        runtime.start(self.stream, "")
        self.addCleanup(runtime.start, None, "")

    def job(self, source, target="", op="convert", **options):
        inputs = source if isinstance(source, list) else [source]
        request = dict(inputs=inputs, operation=op, target=target, options=options, output_dir=self.dest)
        runtime.start(self.stream, inputs[0])
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            results = jobs.execute(request, CAPS)
        for file in results:
            self.assertGreater(file.stat().st_size, 0)
        return results

    def pdf(self):
        import pymupdf
        path = self.root / "muestra.pdf"
        with pymupdf.open() as doc:
            for i in range(3):
                doc.new_page().insert_text((72, 100), f"Texto {i + 1}", fontsize=19)
            doc.set_metadata(dict(author="Autor", title="Original"))
            doc.save(path)
        return path

    def image(self):
        from PIL import Image
        path = self.root / "foto.png"
        im = Image.new("RGB", (320, 160), "red")
        exif = im.getexif()
        exif[315] = "Autor"
        im.save(path, exif=exif)
        return path

    def test_discovery_without_dependencies(self):
        result = subprocess.run([sys.executable, "-S", CLI, "capabilities"], check=True, capture_output=True)
        caps = json.loads(result.stdout)
        self.assertNotIn("pdf", caps["conversions"])
        self.assertIn("json", caps["conversions"]["csv"])
        self.assertFalse(caps["pdf_tools"])
        if not caps["tesseract"]:
            self.assertEqual(caps["languages"], [])

    @unittest.skipUnless(CAPS["office"]["pywin32"], "Requiere pywin32")
    def test_office_does_not_bind_existing_process(self):
        import office_a_pdf
        from unittest.mock import patch
        with patch("win32process.GetWindowThreadProcessId", return_value=(1, 23)), \
                patch("win32api.OpenProcess") as opened:
            self.assertIsNone(office_a_pdf._guardar_instancia(100, {23}))
            opened.assert_not_called()

    def test_cli_protocol_and_collision(self):
        path = self.root / "archivo ñ.csv"
        path.write_text("fecha;objeto\n2026;árbol\n", encoding="utf-8")
        job = dict(inputs=[str(path)], target="json", options={"delimiter": ";"})
        for i in (1, 2):
            result = subprocess.run([sys.executable, CLI, "run"], input=json.dumps(job).encode(),
                                    capture_output=True, check=True)
            events = list(map(json.loads, result.stdout.splitlines()))
            self.assertEqual(events[-1]["type"], "Done")
            percents = [e["percent"] for e in events if e["type"] == "Progress"]
            self.assertEqual(percents, sorted(percents))
            self.assertEqual(percents[-1], 100)
            file = Path(next(e["output"] for e in events if e["type"] == "FileDone"))
            self.assertEqual(file.stem, path.stem + ("_conv" if i == 1 else "_conv_2"))
            self.assertEqual(json.loads(file.read_bytes())[0]["objeto"], "árbol")
        job["target"] = "invalid"
        result = subprocess.run([sys.executable, CLI, "run"], input=json.dumps(job).encode(), capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(json.loads(result.stdout.splitlines()[-1])["type"], "Error")

    def test_optional_ocr_discovery(self):
        from unittest.mock import patch
        missing = dict(CAPS, languages=[], tesseract=None)
        missing["conversions"], _ = capabilities.operations(MODULES, CAPS["office"], None, [])
        self.assertNotIn("ocr", missing["conversions"].get("png", []))
        fake = subprocess.CompletedProcess([], 0, b"List of available languages (2):\nspa\neng\n", b"")
        with patch("capabilities.subprocess.run", return_value=fake):
            self.assertEqual(capabilities.ocr_languages("tesseract"), ["spa", "eng", "spa+eng"])
        if MODULES["PIL"]:
            from image_ops import ocr
            with self.assertRaises(ValueError):
                ocr(self.image(), self.root / "texto.txt", {}, missing)
            output = self.root / "ocr.txt"
            with patch("image_ops.subprocess.run", return_value=subprocess.CompletedProcess([], 0, b"Texto", b"")) as call:
                ocr(self.image(), output, {"language": "spa+eng"}, dict(tesseract="tesseract", languages=["spa+eng"]))
                self.assertEqual(call.call_args.args[0][-1], "spa+eng")
                self.assertEqual(output.read_text().strip(), "Texto")

    def test_no_partial_output_after_failure(self):
        path = self.root / "incorrecto.csv"
        path.write_text("A,B\n1,2\n1,2,3\n", encoding="utf-8")
        with self.assertRaises(ValueError):
            self.job(path, "json")
        self.assertEqual(list(self.dest.iterdir()), [])
        self.assertTrue(path.exists())

    def test_json_across_block_boundary(self):
        import csv
        path = self.root / "entrada.json"
        items = [{"a": "ñ" * 65536}, {"b": 5, "a": "con coma, y comillas \" "} ]
        path.write_text(json.dumps(items, ensure_ascii=False), encoding="utf-8")
        with self.job(path, "csv")[0].open(encoding="utf-8") as f:
            rows = list(csv.reader(f))
        self.assertEqual(rows, [["a", "b"], [items[0]["a"], ""], [items[1]["a"], "5"]])
        for invalid in ("[]", "[1]", "[{},]", "[{}] 3", "[{} {}", "[{]"):
            path.write_text(invalid, encoding="utf-8")
            with self.assertRaises(ValueError):
                self.job(path, "csv")

    @unittest.skipUnless(MODULES["pymupdf"], "Requiere PyMuPDF")
    def test_pdf_tools(self):
        import pymupdf
        path = self.pdf()
        original = path.read_bytes()
        self.assertEqual(jobs.inspect(path)["pages"], 3)
        tasks = [
            ("merge", [path, path], dict(ranges=["3", "2-1"]), [3, 2, 1]),
            ("split", path, dict(pages="1, 3"), [1, 3]),
            ("delete", path, dict(pages="2"), [1, 3]),
            ("reorder", path, dict(pages="3, 1-2"), [3, 1, 2]),
            ("replace", path, dict(page=2, extra=path, source_page=3), [1, 3, 3]),
        ]
        for op, source, options, order in tasks:
            with self.subTest(op=op):
                with pymupdf.open(self.job(source, op=op, **options)[0]) as doc:
                    self.assertEqual([p.get_text().strip() for p in doc], [f"Texto {n}" for n in order])
        parts = self.job(path, op="split", every=2)
        self.assertEqual([jobs.inspect(p)["pages"] for p in parts], [2, 1])
        for invalid in ("0", "4", "a", "1,,3"):
            with self.assertRaises(ValueError):
                self.job(path, op="split", pages=invalid)
        for op, pages in [("delete", "1-3"), ("reorder", "1,1,3")]:
            with self.assertRaises(ValueError):
                self.job(path, op=op, pages=pages)
        for angle in (90, 180, 270):
            with pymupdf.open(self.job(path, op="rotate", degrees=angle, pages="2")[0]) as doc:
                self.assertEqual([p.rotation for p in doc], [0, angle, 0])
        for profile in ("suave", "equilibrado", "fuerte"):
            if MODULES["PIL"] or profile == "suave":
                self.assertEqual(jobs.inspect(self.job(path, op="compress", profile=profile)[0])["pages"], 3)
        with pymupdf.open(self.job(path, op="clean")[0]) as doc:
            self.assertFalse(doc.metadata["author"])
            self.assertFalse(doc.metadata["title"])
        with pymupdf.open(self.job(path, op="watermark", text="PRUEBA", angle=33)[0]) as doc:
            self.assertIn("PRUEBA", doc[0].get_text())
        with pymupdf.open(self.job(path, op="page-numbers")[0]) as doc:
            self.assertIn("1 / 3", doc[0].get_text())
        with pymupdf.open(self.job(path, op="redact", terms=["Texto"])[0]) as doc:
            self.assertNotIn("Texto", doc[0].get_text())
        encrypted = self.job(path, op="protect", password="actual")[0]
        self.assertTrue(jobs.inspect(encrypted)["encrypted"])
        with self.assertRaises(ValueError):
            self.job(encrypted, op="unlock", password="incorrecta")
        self.assertFalse(jobs.inspect(self.job(encrypted, op="unlock", password="actual")[0])["encrypted"])
        self.assertEqual(original, path.read_bytes())
        self.assertFalse(list(self.dest.glob(".tmp*")))
        legacy = subprocess.run([sys.executable, CLI, "pdf", "rotate", path, "--grados", "90", "-o", path],
                                capture_output=True, check=True)
        self.assertNotEqual(Path(json.loads(legacy.stdout)["salida"]), path)
        self.assertEqual(original, path.read_bytes())

    @unittest.skipUnless(MODULES["pymupdf"], "Requiere PyMuPDF")
    def test_pdf_export(self):
        path = self.pdf()
        for target in CAPS["conversions"]["pdf"]:
            with self.subTest(target=target):
                outputs = self.job(path, target, pages="1,3", dpi=100,
                                   language=next(iter(CAPS["languages"]), "eng"))
                if target in ("docx", "pptx", "xlsx"):
                    self.assertEqual(len(outputs), 2)
                    with ZipFile(outputs[0]) as z:
                        self.assertIsNone(z.testzip())
                elif target in ("txt", "md"):
                    text = outputs[0].read_text(encoding="utf-8")
                    self.assertIn("Texto 3", text)
                    self.assertNotIn("Texto 2", text)
                elif target in ("jpg", "png", "webp"):
                    self.assertEqual(len(outputs), 2)

    @unittest.skipUnless(MODULES["PIL"], "Requiere Pillow")
    def test_images(self):
        from PIL import Image
        path = self.image()
        images = []
        for target in ("jpg", "webp", "tiff", "png"):
            result = self.job(path, target, max_width=100, quality=74)[0]
            images.append(result)
            with Image.open(result) as im:
                self.assertEqual(im.size, (100, 50))
                self.assertNotIn(315, im.getexif())
        if CAPS["languages"]:
            self.job(path, "ocr", language=CAPS["languages"][0])
        if MODULES["pymupdf"]:
            import pymupdf
            with pymupdf.open(self.job(images, op="from-images", paper="a4", margin=10)[0]) as doc:
                self.assertEqual(len(doc), 4)
                self.assertEqual(doc[0].rect.width, 842)
            with pymupdf.open(self.job(self.pdf(), op="stamp-sign", extra=path)[0]) as doc:
                self.assertTrue(doc[0].get_images())

    def test_tables(self):
        csv = self.root / "tabla.csv"
        csv.write_text("Nombre,Importe\nÁrbol,=1+1\n", encoding="utf-8")
        tsv = self.job(csv, "tsv")[0]
        js = self.job(tsv, "json")[0]
        self.assertEqual(json.loads(js.read_bytes())[0]["Importe"], "=1+1")
        for path in (csv, tsv, js):
            for target in CAPS["conversions"][path.suffix[1:]]:
                self.job(path, target)
        books = []
        if MODULES["openpyxl"]:
            from openpyxl import load_workbook
            book = self.job(csv, "xlsx")[0]
            wb = load_workbook(book)
            self.assertEqual(wb.active["B2"].data_type, "s")
            wb.create_sheet("Otra").append(["Nombre", "Edad"])
            wb.save(book)
            books.append(book)
        ods = self.root / "datos.ods"
        with ZipFile(ods, "w") as z:
            table = '<t:table t:name="{}"><t:table-row><t:table-cell><t:p>Nombre</t:p></t:table-cell></t:table-row></t:table>'
            z.writestr("content.xml", '<t:body xmlns:t="urn:test">' + table.format("Datos") + table.format("Otra") + "</t:body>")
        books.append(ods)
        for book in books:
            self.assertEqual(jobs.inspect(book)["sheets"], ["Datos", "Otra"])
            for target in CAPS["conversions"][book.suffix[1:]]:
                with self.subTest(ext=book.suffix, target=target):
                    self.assertEqual(len(self.job(book, target)), 2)
                    self.assertEqual(len(self.job(book, target, sheet="Otra")), 1)
            with self.assertRaises(ValueError):
                self.job(book, "csv", sheet="Inexistente")

    @unittest.skipUnless(MODULES["docx"] and MODULES["pymupdf"], "Requiere python-docx y PyMuPDF")
    def test_text_documents(self):
        import pymupdf
        from docx import Document
        for ext, data in [("md", "# Prueba\n\nTexto"), ("txt", "Prueba"),
                          ("html", "<h1>Prueba</h1><script>prohibido</script>")]:
            path = self.root / ("texto." + ext)
            path.write_text(data, encoding="utf-8")
            with pymupdf.open(self.job(path, "pdf")[0]) as doc:
                self.assertIn("Prueba", doc[0].get_text())
                self.assertNotIn("prohibido", doc[0].get_text())
            word = self.job(path, "docx")[0]
            self.assertEqual(Document(word).paragraphs[0].text, "Prueba")
            for target in ("md", "txt", "html"):
                self.assertIn("Prueba", self.job(word, target)[0].read_text(encoding="utf-8"))
            self.job(word, "pdf", backend="python")

    @unittest.skipUnless(MODULES["pptx"], "Requiere python-pptx")
    def test_slides(self):
        from pptx import Presentation
        path = self.root / "ejemplo.pptx"
        deck = Presentation()
        slide = deck.slides.add_slide(deck.slide_layouts[0])
        slide.shapes.title.text = "Portada"
        slide.notes_slide.notes_text_frame.text = "Nota de prueba"
        deck.save(path)
        result = self.job(path, "txt")[0].read_text(encoding="utf-8")
        self.assertIn("Portada", result)
        self.assertIn("Nota de prueba", result)

    @unittest.skipUnless(os.getenv("DOCBRIDGE_TEST_OFFICE") == "1",
                         "Activa DOCBRIDGE_TEST_OFFICE para abrir motores de escritorio")
    def test_native_office(self):
        from docx import Document
        from openpyxl import Workbook
        from pptx import Presentation
        import pymupdf
        doc = Document()
        doc.add_paragraph("Prueba local")
        doc.save(self.root / "prueba.docx")
        deck = Presentation()
        deck.slides.add_slide(deck.slide_layouts[0]).shapes.title.text = "Prueba local"
        deck.save(self.root / "prueba.pptx")
        book = Workbook()
        book.active.append(["Prueba local"])
        book.save(self.root / "prueba.xlsx")
        (self.root / "prueba.rtf").write_text(r"{\rtf1\ansi Prueba local}", encoding="ascii")
        with ZipFile(self.root / "prueba.odt", "w") as z:
            z.writestr("mimetype", "application/vnd.oasis.opendocument.text")
            z.writestr("META-INF/manifest.xml", """<manifest:manifest
                xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
                <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/>
                <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
                </manifest:manifest>""")
            z.writestr("content.xml", """<office:document-content office:version="1.2"
                xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
                xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
                <office:body><office:text><text:p>Prueba local</text:p></office:text></office:body>
                </office:document-content>""")
        for ext, targets in (("docx", ["pdf"]), ("xlsx", ["pdf"]), ("pptx", ["pdf", "jpg", "png", "webp"]),
                             ("rtf", ["pdf", "txt", "docx"]), ("odt", ["pdf", "txt", "docx"])):
            for target in targets:
                if target not in CAPS["conversions"].get(ext, []):
                    continue
                with self.subTest(ext=ext, target=target):
                    backend = "office" if CAPS["office"]["office_disponible"] else "auto"
                    output = self.job(self.root / f"prueba.{ext}", target, backend=backend)[0]
                    if target == "pdf":
                        with pymupdf.open(output) as pdf:
                            self.assertGreater(len(pdf), 0)
                    elif target == "txt":
                        self.assertIn("Prueba", output.read_text(encoding="utf-8-sig"))
                    elif target == "docx":
                        self.assertIn("Prueba", Document(output).paragraphs[0].text)


if __name__ == "__main__":
    unittest.main()
