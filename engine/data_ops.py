"""Lectura tabular local. La primera fila contiene los encabezados."""
import csv
from html import escape
from itertools import chain, islice, repeat
import json
import re
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from capabilities import fmt
from runtime import progress


def sheet_names(path):
    if fmt(path) == "xlsx":
        with ZipFile(path) as z, z.open("xl/workbook.xml") as xml:
            return [e.get("name") for _, e in ET.iterparse(xml) if e.tag.endswith("}sheet")]
    if fmt(path) == "ods":
        return [name for name, _ in ods_events(path, names_only=True)]
    return []


def ods_attr(el, name, default=None):
    return next((v for k, v in el.attrib.items() if k.endswith("}" + name)), default)


def ods_events(path, names_only=False, selected=""):
    with ZipFile(path) as z, z.open("content.xml") as xml:
        name = None
        for event, el in ET.iterparse(xml, events=("start", "end")):
            tag = el.tag.split("}")[-1]
            if tag == "table" and event == "start":
                name = ods_attr(el, "name", "")
                yield name, None
            if event != "end":
                continue
            if tag == "table-row" and name is not None:
                if not names_only and (not selected or selected == name):
                    row, blanks = [], 0
                    for cell in el:
                        if not cell.tag.endswith(("}table-cell", "}covered-table-cell")):
                            continue
                        count = int(ods_attr(cell, "number-columns-repeated", "1"))
                        value = "\n".join("".join(p.itertext()) for p in cell if p.tag.endswith("}p"))
                        value = value or ods_attr(cell, "value", "")
                        if not value:
                            blanks += count
                            continue
                        if len(row) + blanks + count > 16384 or count < 1 or blanks < 0:
                            raise ValueError("Demasiadas columnas en el archivo ODS.")
                        row.extend(repeat("", blanks))
                        row.extend(repeat(value, count))
                        blanks = 0
                    copies = int(ods_attr(el, "number-rows-repeated", "1"))
                    if row:
                        if not 1 <= copies <= 1048576:
                            raise ValueError("Repetición de filas ODS fuera de límites.")
                        yield from repeat((name, row), copies)
                    elif copies == 1:
                        yield name, []
                el.clear()
            if tag == "table":
                el.clear()
                name = None


def json_objects(path, phase):
    """Lee una matriz por bloques. Mantiene solo el objeto en curso y el siguiente bloque."""
    decoder = json.JSONDecoder()
    size = max(path.stat().st_size, 1)
    invalid = "El JSON debe ser una lista de objetos con campos por columna."
    with path.open(encoding="utf-8-sig") as source:
        buffer = ""
        eof = False

        def refill():
            nonlocal buffer, eof
            block = source.read(65536)
            buffer += block
            eof = not block
            progress(phase + source.buffer.tell() / size, 2,
                     "Leyendo columnas JSON" if phase == 0 else "Exportando filas JSON")

        def peek():
            nonlocal buffer
            buffer = buffer.lstrip()
            while not buffer and not eof:
                refill()
                buffer = buffer.lstrip()
            return buffer[:1]

        if peek() != "[":
            raise ValueError(invalid)
        buffer = buffer[1:]
        while True:
            if peek() != "{":
                raise ValueError(invalid)
            while True:
                try:
                    obj, end = decoder.raw_decode(buffer)
                    break
                except json.JSONDecodeError as exc:
                    if eof:
                        raise ValueError("Hay un objeto JSON incompleto o mal formado.") from exc
                    refill()
            yield obj
            buffer = buffer[end:]
            token = peek()
            buffer = buffer[1:]
            if token == "]" and not peek():
                return
            if token != ",":
                raise ValueError(invalid)


def sheets(path, options):
    ext, selected = fmt(path), options.get("sheet", "")
    if ext == "xlsx":
        from openpyxl import load_workbook
        wb = load_workbook(path, read_only=True, data_only=True, keep_links=False)
        try:
            for ws in wb.worksheets:
                if not selected or ws.title == selected:
                    yield ws.title, ws.iter_rows(values_only=True), ws.max_row
        finally:
            wb.close()
    elif ext == "ods":
        from itertools import groupby
        for name, events in groupby(ods_events(path, selected=selected), key=lambda p: p[0]):
            if not selected or selected == name:
                yield name, (row for _, row in events if row is not None), None
    elif ext == "json":
        names = list(dict.fromkeys(k for obj in json_objects(path, 0) for k in obj))
        values = ([obj.get(k) for k in names] for obj in json_objects(path, 1))
        yield "", chain([names], values), None
    else:
        with path.open(encoding="utf-8-sig", newline="") as f:
            delim = "\t" if ext == "tsv" else options.get("delimiter", ",")
            size = path.stat().st_size
            def csv_rows():
                for i, row in enumerate(csv.reader(f, delimiter=delim)):
                    if i and i % 256 == 0:
                        progress(f.buffer.tell(), size, f"Leyendo fila {i + 1}")
                    yield row
            yield "", csv_rows(), None


def scalar(value):
    if isinstance(value, (dict, list)):
        return json.dumps(value, ensure_ascii=False)
    return "" if value is None else str(value)


def write_xlsx(path, rows):
    from openpyxl import Workbook
    from openpyxl.cell import WriteOnlyCell
    from openpyxl.styles import Font, PatternFill
    from openpyxl.utils import get_column_letter
    wb = Workbook(write_only=True)
    ws = wb.create_sheet("Datos")
    ws.freeze_panes = "A2"
    sample = list(islice(rows, 100))
    for i in range(max((len(row) for row in sample), default=0)):
        width = max(len(scalar(row[i])) for row in sample if i < len(row))
        ws.column_dimensions[get_column_letter(i + 1)].width = min(60, max(12, width + 3))
    font, fill = Font(bold=True, color="FFFFFF"), PatternFill("solid", fgColor="184761")
    for index, row in enumerate(chain(sample, rows)):
        cells = []
        for val in row:
            cell = WriteOnlyCell(ws, value=scalar(val) if isinstance(val, (dict, list)) else val)
            if isinstance(cell.value, str):
                if isinstance(val, str) and len(val) > 32767:
                    raise ValueError("Una celda supera los 32.767 caracteres de Excel.")
                cell.data_type = "s"  # No interpretar fórmulas procedentes de texto.
            if not index:
                cell.font, cell.fill = font, fill
            cells.append(cell)
        ws.append(cells)
    wb.save(path)


def table_blocks(rows):
    header = next(rows, [])
    first = True
    while True:
        group = list(islice(rows, 35))
        if not first and not group:
            return
        first = False
        def line(row, tag):
            return "<tr>" + "".join(f"<{tag}>{escape(scalar(c))}</{tag}>" for c in row) + "</tr>"
        if header or group:
            yield "<table>" + line(header, "th") + "".join(line(row, "td") for row in group) + "</table>"
        else:
            yield "<p>Hoja vacía</p>"
        if len(group) < 35:
            return


def write_table(output, rows, options):
    target = fmt(output)
    if target == "xlsx":
        return write_xlsx(output, rows)
    if target == "pdf":
        from office_ops import render_pdf
        return render_pdf(table_blocks(rows), output, landscape=True)
    with output.open("w", encoding="utf-8", newline="") as out:
        if target in ("csv", "tsv"):
            delimiter = "\t" if target == "tsv" else options.get("delimiter", ",")
            csv.writer(out, delimiter=delimiter).writerows(rows)
        elif target == "json":
            names = [scalar(v) for v in next(rows, [])]
            if len(set(names)) != len(names) or not all(names):
                raise ValueError("Para JSON, usa encabezados únicos y no vacíos.")
            out.write("[")
            for i, row in enumerate(rows):
                if len(row) > len(names):
                    raise ValueError(f"La fila {i + 2} tiene más valores que encabezados.")
                out.write(",\n" if i else "\n")
                json.dump(dict(zip(names, chain(row, repeat(None)))), out, ensure_ascii=False, default=str)
            out.write("\n]\n")
        else:
            for index, row in enumerate(rows):
                fields = [scalar(c).replace("|", r"\|").replace("\n", "<br>") for c in row]
                out.write("| " + " | ".join(fields) + " |\n")
                if not index:
                    out.write("|" + "---|" * len(row) + "\n")


def convert(path, output, options):
    if options.get("delimiter", ",") not in (",", ";", "\t", "|"):
        raise ValueError("Elige un delimitador válido.")
    outputs = []
    names = sheet_names(path)
    if options.get("sheet") and names and options["sheet"] not in names:
        raise ValueError("No existe la hoja seleccionada. Disponibles: " + ", ".join(names))
    count = 1 if options.get("sheet") else max(len(names), 1)
    for i, (name, rows, total) in enumerate(sheets(path, options)):
        dest = output
        if name and count > 1:
            safe = re.sub(r'[<>:"/\\|?*\x00-\x1f]', "_", name)[:70]
            dest = output.with_stem(f"{output.stem}_{i + 1:02}_{safe}")

        def tracked():
            for n, row in enumerate(rows):
                if n % 256 == 0:
                    progress(i + (n / total if total else 0), count, f"Procesando fila {n + 1}")
                yield row
        write_table(dest, tracked(), options)
        outputs.append(dest)
        progress(i + 1, count, "Tabla exportada")
    if not outputs:
        raise ValueError("No hay hojas que exportar.")
    return outputs
