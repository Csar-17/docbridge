# DocBridge

Aplicación portátil de escritorio para Windows (Rust + `eframe`/`glow`) que envuelve el motor local en Python para conversión y utilidades PDF/Office **100% offline**, sin telemetría y sin subir documentos a la nube.

## Estructura del proyecto

```text
docbridge/
├── Cargo.toml
├── .gitignore
├── README.md
├── engine/
│   ├── docbridge_engine.py   # Interfaz CLI JSON unificada (UTF-8)
│   ├── pdf_a_docx.py         # PDF -> DOCX con auditoría de fidelidad
│   ├── pdf_a_pptx.py         # PDF -> PPTX editable sin rasterizar diapositivas
│   ├── pdf_a_xlsx.py         # Extracción de tablas PDF -> XLSX
│   ├── office_a_pdf.py       # DOCX/PPTX/XLSX -> PDF (Office COM / LibreOffice)
│   └── pdf_tools.py          # Unir, dividir, rotar, comprimir, firmar, censurar, etc.
└── crates/
    ├── core/                 # Detección de entorno, configuración y ejecución silenciosa
    └── gui/                  # Interfaz ligera en tema oscuro (eframe/glow)
```

## Requisitos de Python y entorno

- **Python 3.12+** (recomendado en entorno virtual `.venv`).
- Paquetes requeridos en el `.venv`:
  - `pymupdf`
  - `pdf2docx`
  - `python-docx`
  - `python-pptx`
  - `openpyxl`
  - `pillow`
  - `pywin32` (para exportar Office -> PDF mediante Microsoft Office COM en Windows; opcionalmente LibreOffice `soffice.exe`).

## Detección automática (modo portable)

DocBridge busca `python.exe` en este orden:
1. Ruta guardada manualmente en `%APPDATA%\docbridge\config.json` (desde **Ajustes**).
2. `<carpeta_exe>\.venv\Scripts\python.exe`
3. `.\.venv\Scripts\python.exe`
4. `E:\proyectos-test\pdfbridge\.venv\Scripts\python.exe`
5. `python` / `py` en el `PATH` del sistema.

Y busca `engine\docbridge_engine.py` en:
1. Ruta guardada manualmente.
2. `<carpeta_exe>\engine\docbridge_engine.py`
3. `.\engine\docbridge_engine.py`
4. `E:\proyectos-rust\docbridge\engine\docbridge_engine.py`

Para distribución portátil basta copiar `docbridge.exe` junto a las carpetas `engine\` y `.venv\`.

## Compilación

```powershell
cargo check --workspace
cargo test --workspace
cargo build --release
```

El binario optimizado se genera en `target\release\docbridge.exe`.

## Uso rápido

- **Barra superior**: muestra el estado de Python/venv, el motor `docbridge_engine.py` y Office COM / LibreOffice, además de **Ajustes** y **Re-verificar**.
- **Arrastrar y soltar**: suelta archivos PDF, Office o imágenes directamente sobre la ventana.
- **1. Convertir**: inspección automática de PDFs (`docx` vertical vs `pptx` horizontal), conversión a DOCX/PPTX/XLSX, exportación Office -> PDF y visor de auditoría.
- **2. Organizar PDF**: unir, dividir por rangos o por página, reemplazar páginas, rotar, PDF a imágenes e imágenes a PDF.
- **3. Comprimir / Firmar / Seguridad**: compresión (`balanced`/`lossless`), estampar firma PNG (quitando fondo blanco), marca de agua, numeración, cifrado AES-256 / desbloqueo y censura real (`redact`).
