# DocBridge

**Offline document conversion and PDF tools for Windows.** Local processing, no account, no telemetry.

DocBridge convierte documentos en el equipo con una interfaz Rust (`eframe` y `glow`) y un motor Python modular. Permite arrastrar archivos o carpetas, revisar los datos básicos antes de convertir y seguir cada resultado en la cola. Los documentos permanecen en las rutas elegidas. DocBridge no envía archivos a servicios externos.

## Inicio rápido en Windows

Usa Rust estable con el compilador MSVC, las herramientas de compilación de Visual Studio para C++ y Python 3.12 de 64 bits. Desde la raíz del repositorio, en PowerShell, ejecuta lo siguiente.

```powershell
py -3.12 -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r engine\requirements.txt
.\.venv\Scripts\python.exe engine\docbridge_engine.py capabilities
cargo run --release -p docbridge
```

La instalación inicial puede necesitar Internet. Para preparar otro equipo sin conexión, descarga las ruedas en un equipo Windows con la misma arquitectura y versión de Python. Copia la carpeta `wheels`, el motor y el ejecutable al destino.

```powershell
.\.venv\Scripts\python.exe -m pip download -r engine\requirements.txt -d wheels
# En el equipo sin conexión, tras crear .venv
.\.venv\Scripts\python.exe -m pip install --no-index --find-links wheels -r engine\requirements.txt
```

Para añadir PDF a DOCX y la automatización de Microsoft Office, sustituye `requirements.txt` por `requirements-optional.txt` en los comandos anteriores. Los extras incluyen la base. LibreOffice, Pandoc, Microsoft Office y Tesseract se instalan por separado y se detectan localmente. Tras instalar un componente, pulsa **Guardar y volver a detectar** en **Motor y diagnóstico**.

## Qué se puede hacer

La aplicación ofrece los destinos compartidos por todos los archivos seleccionados y disponibles en el equipo.

| Entrada | Salidas o acciones | Dependencias y alcance |
| --- | --- | --- |
| PDF | Unir por rangos, dividir cada N páginas, extraer, rotar, reordenar, borrar y reemplazar | PyMuPDF |
| PDF | Compresión suave, equilibrada o fuerte, contraseña AES-256, desbloqueo con la clave actual, metadatos, numeración, marca de agua, firma visual y censura de texto | PyMuPDF. Pillow para imágenes y firma |
| PDF | TXT, Markdown, PNG, JPG y WebP a 100, 150, 200 o 300 DPI | Base. El texto debe ser seleccionable |
| PDF | PPTX editable, XLSX de tablas, DOCX con informe | Base para PPTX y XLSX. DOCX requiere `pdf2docx` |
| DOCX | TXT, Markdown, HTML y PDF | Base. Word o LibreOffice para conservar la maquetación al exportar PDF |
| TXT, Markdown, HTML | DOCX y PDF | Base. Texto, títulos y listas sencillas. Se omiten scripts y recursos externos |
| PPTX | TXT con notas por diapositiva, PDF, PNG, JPG y WebP | Base para TXT. PowerPoint o LibreOffice para renderizar |
| ODT, RTF | PDF, DOCX y TXT | Word o LibreOffice. Pandoc como alternativa para DOCX y TXT cuando acepta el origen |
| DOC, PPT, XLS, ODP | PDF | Aplicación de Office correspondiente con `pywin32` o LibreOffice |
| XLSX, ODS | CSV, TSV, JSON, tabla Markdown y PDF por hoja | Base. Con Office o LibreOffice se puede exportar el libro completo a PDF con su diseño |
| CSV, TSV, JSON | Conversión entre los tres, tabla Markdown y XLSX con encabezados y anchos ajustados | Biblioteca estándar. XLSX necesita `openpyxl` |
| PNG, JPG, WebP, TIFF y BMP | PNG, JPG, WebP, TIFF y PDF con márgenes en mm, orientación y papel A4, Carta o automático | Pillow. Para PDF se añade PyMuPDF |
| PDF e imágenes | TXT mediante OCR | Tesseract con datos `spa`, `eng` o ambos. Se ejecuta el binario local directamente |

### Uso y límites

- **Convertir** recomienda DOCX o PPTX según la orientación de una muestra del PDF. La inspección detallada comprueba también texto, imágenes y tablas. Una selección manual prevalece.
- **Herramientas PDF** admite rangos como `1-3, 5, 8-10`, `4-1` o `3-`. Déjalos vacíos para procesar todas las páginas. Reordenar requiere una permutación completa. En Dividir, el valor 0 crea un único PDF y 1 crea uno por página. En Unir, usa las flechas y un rango por archivo.
- **Comprimir** optimiza los streams en los tres perfiles. Equilibrado y fuerte prueban a reducir imágenes y conservan las que no mejoran suficientemente. Una copia puede crecer. La firma es una imagen. La censura busca texto seleccionable, por lo que hay que revisar el resultado en documentos escaneados. La limpieza borra los metadatos generales y XML del PDF.
- **Datos y tablas** exporta una hoja o todas por separado. El PDF tabular usa valores guardados y no recalcula fórmulas. Para JSON se necesitan encabezados únicos y no vacíos. Al importar JSON se espera una lista de objetos. El motor la lee por bloques en dos pasadas para detectar incluso las columnas que aparecen en las últimas filas.
- **Imágenes a PDF / Lote** combina la lista en orden al elegir PDF. En **Convertir** cada imagen produce su propio archivo. El ancho 0 mantiene la resolución. La conversión entre imágenes usa el primer fotograma. El PDF y el OCR recorren todas las páginas del TIFF.
- **Cola e historial** permite cancelar el trabajo actual o el lote, reintentar fallidos, consultar avisos e informes y abrir archivos o carpetas. La cola y los informes visibles en la interfaz son de la sesión. Los resultados publicados permanecen en disco. La vista previa de TXT muestra hasta 128 KiB.
- El motor escribe primero en un directorio temporal y publica cada archivo terminado con un nombre libre, como `informe_conv.pdf` o `informe_conv_2.pdf`. Los trabajos con varias salidas pueden conservar archivos ya publicados si se interrumpen durante la publicación. El progreso refleja etapas, páginas o archivos completados. Los motores externos pueden permanecer en un mismo porcentaje durante la exportación.

## Modo portable y ajustes

El ejecutable se genera en `target\release\docbridge.exe`. Para distribuirlo, coloca junto a él la carpeta `engine\` y prepara un intérprete local con sus paquetes. DocBridge reconoce también una distribución portable en `python\python.exe` junto al ejecutable. Un entorno virtual de Windows puede depender de la instalación de Python de origen. Para trasladarlo a otra máquina, recrea `.venv` o selecciona allí un intérprete compatible.

Las rutas manuales tienen prioridad. Se buscan `.venv\Scripts\python.exe` y `engine\docbridge_engine.py` junto al ejecutable, en el directorio de trabajo y en la raíz del proyecto al ejecutar desde `target`. Por compatibilidad con el proyecto anterior, también se comprueba el entorno de desarrollo `E:\proyectos-test\pdfbridge\.venv` antes de buscar `python` o `py` en el PATH.

Por defecto se guardan las rutas y preferencias en `%APPDATA%\docbridge\config.json`. Para llevar los ajustes con la aplicación, crea un archivo `docbridge_config.json` con `{}` junto al ejecutable. Se recuerdan el destino y opciones como compresión, calidad, papel, DPI, idioma y delimitador. Las contraseñas viajan por la entrada estándar y no se guardan en la configuración.

## Motor y protocolo

`crates/core` detecta dependencias, inspecciona archivos y gestiona la cola con hilos y canales. `crates/gui` recibe eventos y solicita repintado cuando hay cambios. En Windows se usa `CREATE_NO_WINDOW` y un Job Object para incluir los procesos hijos del motor. Se pide la cancelación cooperativa antes de forzar el cierre del árbol. Las aplicaciones COM se cierran en su bloque de limpieza y, cuando se identifica una instancia nueva por su ventana, se asocian a un grupo independiente.

`engine/docbridge_engine.py` conserva `health`, `pdf`, `pdf-to-docx`, `pdf-to-pptx`, `pdf-to-xlsx` y `office-to-pdf`. Los comandos de diagnóstico devuelven JSON. `run` acepta un trabajo JSON por la entrada estándar y devuelve eventos JSON Lines UTF-8 por la salida estándar.

```powershell
$python = ".\.venv\Scripts\python.exe"
& $python engine\docbridge_engine.py capabilities
& $python engine\docbridge_engine.py inspect .\informe.pdf .\datos.xlsx
'{"operation":"convert","inputs":["informe.pdf"],"target":"webp","options":{"pages":"1,3-4","dpi":150}}' | & $python engine\docbridge_engine.py run
'{"operation":"merge","inputs":["a.pdf","b.pdf"],"output_dir":"salidas","options":{"ranges":["2-3","1"]}}' | & $python engine\docbridge_engine.py run
'{"operation":"compress","inputs":["informe.pdf"],"options":{"profile":"equilibrado","clean":true}}' | & $python engine\docbridge_engine.py run
```

Usa una petición por archivo, salvo para `merge` y `from-images`. Los eventos tienen el campo `type` con valores `Progress`, `FileDone`, `Warning`, `Error` o `Done`. El cliente verifica tanto el evento final como el código del proceso. Los detalles técnicos se separan de los mensajes para el usuario.

## Pruebas y compilación

```powershell
cargo test
cargo clippy --workspace --all-targets -- -D warnings
.\.venv\Scripts\python.exe -m unittest discover -s engine -v
cargo build --release
```

Para probar también las aplicaciones de escritorio instaladas, cierra las presentaciones abiertas y define `$env:DOCBRIDGE_TEST_OFFICE = "1"` antes de ejecutar los tests de Python. Las pruebas generan los documentos en carpetas temporales.

El código de DocBridge se distribuye bajo la [licencia MIT](LICENSE). Cada dependencia y motor externo conserva su propia licencia.
