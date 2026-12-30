//! Modelos de datos compartidos entre el motor Python y la interfaz de DocBridge.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserConfig {
    #[serde(default)]
    pub python_path: Option<PathBuf>,
    #[serde(default)]
    pub engine_path: Option<PathBuf>,
    #[serde(default)]
    pub presets: Presets,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Presets {
    pub output_dir: String,
    pub profile: String,
    pub dpi: u32,
    pub quality: u8,
    pub max_width: u32,
    pub strip_exif: bool,
    pub paper: String,
    pub orientation: String,
    pub margin: u32,
    pub delimiter: String,
    pub language: String,
    pub backend: String,
}

impl Default for Presets {
    fn default() -> Self {
        Self {
            output_dir: String::new(),
            profile: "equilibrado".into(),
            dpi: 150,
            quality: 88,
            max_width: 0,
            strip_exif: true,
            paper: "auto".into(),
            orientation: "auto".into(),
            margin: 0,
            delimiter: ",".into(),
            language: "spa".into(),
            backend: "auto".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSource {
    Saved,
    PortableExeVenv,
    PortablePython,
    WorkingDirVenv,
    LegacyTestVenv,
    SystemPath,
    PortableExeEngine,
    WorkingDirEngine,
    WorkspaceEngine,
    NotFound,
}

impl PathSource {
    pub fn label_es(self) -> &'static str {
        match self {
            Self::Saved => "Configurada por el usuario",
            Self::PortableExeVenv => "Entorno .venv junto al ejecutable",
            Self::PortablePython => "Python portable junto al ejecutable",
            Self::WorkingDirVenv => "Entorno .venv en carpeta actual",
            Self::LegacyTestVenv => "Entorno .venv en E:\\proyectos-test\\pdfbridge",
            Self::SystemPath => "Python del PATH del sistema",
            Self::PortableExeEngine => "Motor junto al ejecutable",
            Self::WorkingDirEngine => "Motor en carpeta actual",
            Self::WorkspaceEngine => "Motor del proyecto",
            Self::NotFound => "No encontrado",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DetectedEnvironment {
    pub python_path: Option<PathBuf>,
    pub python_source: PathSource,
    pub engine_path: Option<PathBuf>,
    pub engine_source: PathSource,
    pub config_file: PathBuf,
}

impl DetectedEnvironment {
    pub fn is_ready(&self) -> bool {
        self.python_path.is_some() && self.engine_path.is_some()
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PythonModulesStatus {
    #[serde(default)]
    pub pymupdf: bool,
    #[serde(default)]
    pub pdf2docx: bool,
    #[serde(default)]
    pub docx: bool,
    #[serde(default)]
    pub pptx: bool,
    #[serde(default)]
    pub openpyxl: bool,
    #[serde(default, rename = "PIL")]
    pub pil: bool,
    #[serde(default)]
    pub win32com: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct OfficeComApps {
    #[serde(default)]
    pub word: bool,
    #[serde(default)]
    pub powerpoint: bool,
    #[serde(default)]
    pub excel: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct OfficeStatus {
    #[serde(default)]
    pub pywin32: bool,
    #[serde(default)]
    pub office_com: OfficeComApps,
    #[serde(default)]
    pub office_disponible: bool,
    #[serde(default)]
    pub libreoffice: Option<String>,
    #[serde(default)]
    pub libreoffice_disponible: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct HealthReport {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub python: String,
    #[serde(default)]
    pub python_version: String,
    #[serde(default)]
    pub modulos: PythonModulesStatus,
    #[serde(default)]
    pub listo_pdf_core: bool,
    #[serde(default)]
    pub listo_docx: bool,
    #[serde(default)]
    pub listo_pptx: bool,
    #[serde(default)]
    pub listo_xlsx: bool,
    #[serde(default)]
    pub office: OfficeStatus,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OfficeEngineMode {
    #[default]
    Auto,
    Office,
    LibreOffice,
}

impl OfficeEngineMode {
    pub fn as_cli_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Office => "office",
            Self::LibreOffice => "libreoffice",
        }
    }

    pub fn label_es(self) -> &'static str {
        match self {
            Self::Auto => "Automático (Office COM -> LibreOffice)",
            Self::Office => "Solo Microsoft Office COM",
            Self::LibreOffice => "Solo LibreOffice",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PdfToDocxRequest {
    pub pdf: PathBuf,
    pub salida: Option<PathBuf>,
    pub con_tablas_stream: bool,
    pub sin_limpiar_vinetas: bool,
}

#[derive(Debug, Clone)]
pub struct PdfToPptxRequest {
    pub pdf: PathBuf,
    pub salida: Option<PathBuf>,
    pub invertir_rotacion_img: bool,
}

#[derive(Debug, Clone)]
pub struct PdfToXlsxRequest {
    pub pdf: PathBuf,
    pub salida: Option<PathBuf>,
    pub una_hoja: bool,
}

#[derive(Debug, Clone)]
pub struct OfficeToPdfRequest {
    pub entrada: PathBuf,
    pub salida: Option<PathBuf>,
    pub motor: OfficeEngineMode,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ConvertReportResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub entrada: String,
    #[serde(default)]
    pub salida: String,
    #[serde(default)]
    pub tamano_bytes: u64,
    #[serde(default)]
    pub reporte_path: String,
    #[serde(default)]
    pub reporte: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfToXlsxResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub entrada: String,
    #[serde(default)]
    pub salida: String,
    #[serde(default)]
    pub paginas: u32,
    #[serde(default)]
    pub tablas_extraidas: u32,
    #[serde(default)]
    pub alertas: Vec<String>,
    #[serde(default)]
    pub tamano_bytes: u64,
    #[serde(default)]
    pub reporte_path: String,
    #[serde(default)]
    pub reporte: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct OfficeToPdfResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub entrada: String,
    #[serde(default)]
    pub salida: String,
    #[serde(default)]
    pub motor: String,
    #[serde(default)]
    pub tamano_bytes: u64,
    #[serde(default)]
    pub advertencias: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfInspectResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub archivo: String,
    #[serde(default)]
    pub tamano_bytes: u64,
    #[serde(default)]
    pub cifrado: bool,
    #[serde(default)]
    pub paginas: u32,
    #[serde(default)]
    pub horizontales: u32,
    #[serde(default)]
    pub orientacion: String,
    #[serde(default)]
    pub escaneadas: u32,
    #[serde(default)]
    pub caracteres: u64,
    #[serde(default)]
    pub imagenes: u32,
    #[serde(default)]
    pub tablas_muestra: u32,
    #[serde(default)]
    pub recomendado: String,
    #[serde(default)]
    pub metadatos: HashMap<String, Option<String>>,
}

#[derive(Debug, Clone)]
pub struct PdfMergeRequest {
    pub archivos: Vec<PathBuf>,
    pub salida: PathBuf,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfMergeResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub archivos: usize,
    #[serde(default)]
    pub paginas: u32,
    #[serde(default)]
    pub salida: String,
    #[serde(default)]
    pub tamano_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct PdfSplitRequest {
    pub pdf: PathBuf,
    pub paginas: String,
    pub salida: PathBuf,
    pub por_pagina: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfSplitResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub paginas_extraidas: u32,
    #[serde(default)]
    pub salidas: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PdfReplaceRequest {
    pub base: PathBuf,
    pub pagina: u32,
    pub con: PathBuf,
    pub pagina_origen: u32,
    pub salida: PathBuf,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfReplaceResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub pagina_reemplazada: u32,
    #[serde(default)]
    pub salida: String,
    #[serde(default)]
    pub tamano_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotateDegrees {
    Deg90,
    Deg180,
    Deg270,
}

impl RotateDegrees {
    pub fn as_u16(self) -> u16 {
        match self {
            Self::Deg90 => 90,
            Self::Deg180 => 180,
            Self::Deg270 => 270,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PdfRotateRequest {
    pub pdf: PathBuf,
    pub grados: RotateDegrees,
    pub paginas: String,
    pub salida: PathBuf,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfRotateResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub paginas_rotadas: u32,
    #[serde(default)]
    pub grados: u16,
    #[serde(default)]
    pub salida: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressMode {
    Lossless,
    Balanced,
}

impl CompressMode {
    pub fn as_cli_str(self) -> &'static str {
        match self {
            Self::Lossless => "lossless",
            Self::Balanced => "balanced",
        }
    }

    pub fn label_es(self) -> &'static str {
        match self {
            Self::Lossless => "Sin pérdida (solo estructura y metadatos)",
            Self::Balanced => "Balanceado (recompresión inteligente de imágenes)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PdfCompressRequest {
    pub pdf: PathBuf,
    pub salida: PathBuf,
    pub modo: CompressMode,
    pub max_px: u32,
    pub calidad: u8,
    pub limpiar_meta: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfCompressResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub modo: String,
    #[serde(default)]
    pub imagenes_recomp: u32,
    #[serde(default)]
    pub antes_bytes: u64,
    #[serde(default)]
    pub despues_bytes: u64,
    #[serde(default)]
    pub ahorro_pct: f64,
    #[serde(default)]
    pub salida: String,
}

#[derive(Debug, Clone)]
pub struct PdfStampSignRequest {
    pub pdf: PathBuf,
    pub firma: PathBuf,
    pub paginas: String,
    pub pos_x: f32,
    pub pos_y: f32,
    pub ancho_pct: f32,
    pub quitar_fondo: bool,
    pub umbral: u8,
    pub salida: PathBuf,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfStampSignResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub paginas: u32,
    #[serde(default)]
    pub fondo_eliminado: bool,
    #[serde(default)]
    pub salida: String,
}

#[derive(Debug, Clone)]
pub struct PdfWatermarkRequest {
    pub pdf: PathBuf,
    pub texto: String,
    pub paginas: String,
    pub tamano: f32,
    pub angulo: f32,
    pub opacidad: f32,
    pub salida: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageNumberPosition {
    Izq,
    Centro,
    Der,
}

impl PageNumberPosition {
    pub fn as_cli_str(self) -> &'static str {
        match self {
            Self::Izq => "izq",
            Self::Centro => "centro",
            Self::Der => "der",
        }
    }

    pub fn label_es(self) -> &'static str {
        match self {
            Self::Izq => "Izquierda",
            Self::Centro => "Centro",
            Self::Der => "Derecha",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PdfPageNumbersRequest {
    pub pdf: PathBuf,
    pub salida: PathBuf,
    pub posicion: PageNumberPosition,
    pub formato: String,
    pub desde: u32,
    pub tamano: f32,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfPagesOutputResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub paginas: u32,
    #[serde(default)]
    pub salida: String,
}

#[derive(Debug, Clone)]
pub struct PdfProtectRequest {
    pub pdf: PathBuf,
    pub password: String,
    pub owner_password: Option<String>,
    pub salida: PathBuf,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfProtectResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub cifrado: String,
    #[serde(default)]
    pub salida: String,
}

#[derive(Debug, Clone)]
pub struct PdfUnlockRequest {
    pub pdf: PathBuf,
    pub password: String,
    pub salida: PathBuf,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfBasicOutputResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub salida: String,
}

#[derive(Debug, Clone)]
pub struct PdfRedactRequest {
    pub pdf: PathBuf,
    pub buscar: Vec<String>,
    pub limpiar_meta: bool,
    pub salida: PathBuf,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfRedactResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub zonas_eliminadas: u32,
    #[serde(default)]
    pub metadatos_borrados: bool,
    #[serde(default)]
    pub salida: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormatOption {
    Png,
    Jpg,
}

impl ImageFormatOption {
    pub fn as_cli_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
        }
    }

    pub fn label_es(self) -> &'static str {
        match self {
            Self::Png => "PNG (sin pérdida)",
            Self::Jpg => "JPG (ligero)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PdfToImagesRequest {
    pub pdf: PathBuf,
    pub salida: PathBuf,
    pub paginas: String,
    pub formato: ImageFormatOption,
    pub dpi: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfToImagesResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub cantidad: usize,
    #[serde(default)]
    pub salidas: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PdfFromImagesRequest {
    pub imagenes: Vec<PathBuf>,
    pub salida: PathBuf,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PdfFromImagesResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub operacion: String,
    #[serde(default)]
    pub paginas: usize,
    #[serde(default)]
    pub salida: String,
    #[serde(default)]
    pub tamano_bytes: u64,
}
