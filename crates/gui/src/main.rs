//! DocBridge — Interfaz portátil de escritorio en Windows para conversión y utilidades PDF 100% locales.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use docbridge_core::{
    detect_environment, load_config, open_containing_folder, open_file, save_config,
    CompressMode, ConvertReportResult, DetectedEnvironment, EngineError, EngineOutput,
    EngineRunner, HealthReport, ImageFormatOption, OfficeEngineMode, OfficeToPdfRequest,
    OfficeToPdfResult, PageNumberPosition, PdfBasicOutputResult, PdfCompressRequest,
    PdfCompressResult, PdfFromImagesRequest, PdfFromImagesResult, PdfInspectResult,
    PdfMergeRequest, PdfMergeResult, PdfPageNumbersRequest, PdfPagesOutputResult,
    PdfProtectRequest, PdfProtectResult, PdfRedactRequest, PdfRedactResult, PdfReplaceRequest,
    PdfReplaceResult, PdfRotateRequest, PdfRotateResult, PdfSplitRequest, PdfSplitResult,
    PdfStampSignRequest, PdfStampSignResult, PdfToDocxRequest, PdfToImagesRequest,
    PdfToImagesResult, PdfToPptxRequest, PdfToXlsxRequest, PdfToXlsxResult, PdfUnlockRequest,
    PdfWatermarkRequest, RotateDegrees, UserConfig,
};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, Margin, RichText, Stroke, Ui, vec2,
};

// Paleta oscura consistente con utilidades portables (sin telemetría, ligera y legible).
const BG: Color32 = Color32::from_rgb(14, 19, 25);
const PANEL: Color32 = Color32::from_rgb(22, 29, 37);
const CARD: Color32 = Color32::from_rgb(28, 36, 46);
const BORDER: Color32 = Color32::from_rgb(42, 54, 65);
const ACCENT: Color32 = Color32::from_rgb(76, 230, 195);
const ACCENT_SOFT: Color32 = Color32::from_rgb(23, 62, 63);
const TEXT: Color32 = Color32::from_rgb(218, 228, 238);
const MUTED: Color32 = Color32::from_rgb(142, 163, 181);
const SUCCESS: Color32 = Color32::from_rgb(86, 220, 164);
const SUCCESS_BG: Color32 = Color32::from_rgb(21, 56, 44);
const WARNING: Color32 = Color32::from_rgb(245, 185, 92);
const WARNING_BG: Color32 = Color32::from_rgb(59, 44, 22);
const DANGER: Color32 = Color32::from_rgb(242, 118, 112);
const DANGER_BG: Color32 = Color32::from_rgb(63, 28, 30);

fn main() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_title("DocBridge — Conversor y Utilidades PDF Locales")
        .with_inner_size([1120.0, 800.0])
        .with_min_inner_size([860.0, 580.0])
        .with_resizable(true);

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "DocBridge",
        options,
        Box::new(|cc| Ok(Box::new(DocBridgeApp::new(&cc.egui_ctx)))),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MainTab {
    Convertir,
    Organizar,
    Seguridad,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PdfConvertTarget {
    Docx,
    Pptx,
    Xlsx,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OrganizeTool {
    Merge,
    Split,
    Replace,
    Rotate,
    ToImages,
    FromImages,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SecurityTool {
    Compress,
    StampSign,
    Watermark,
    PageNumbers,
    ProtectUnlock,
    Redact,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProtectAction {
    Protect,
    Unlock,
}

enum WorkerEvent {
    Health {
        generation: u64,
        result: Result<EngineOutput<HealthReport>, EngineError>,
    },
    Inspect {
        path: PathBuf,
        result: Result<EngineOutput<PdfInspectResult>, EngineError>,
    },
    PdfToDocx(Result<EngineOutput<ConvertReportResult>, EngineError>),
    PdfToPptx(Result<EngineOutput<ConvertReportResult>, EngineError>),
    PdfToXlsx(Result<EngineOutput<PdfToXlsxResult>, EngineError>),
    OfficeToPdf(Result<EngineOutput<OfficeToPdfResult>, EngineError>),
    Merge(Result<EngineOutput<PdfMergeResult>, EngineError>),
    Split(Result<EngineOutput<PdfSplitResult>, EngineError>),
    Replace(Result<EngineOutput<PdfReplaceResult>, EngineError>),
    Rotate(Result<EngineOutput<PdfRotateResult>, EngineError>),
    ToImages(Result<EngineOutput<PdfToImagesResult>, EngineError>),
    FromImages(Result<EngineOutput<PdfFromImagesResult>, EngineError>),
    Compress(Result<EngineOutput<PdfCompressResult>, EngineError>),
    StampSign(Result<EngineOutput<PdfStampSignResult>, EngineError>),
    Watermark(Result<EngineOutput<PdfPagesOutputResult>, EngineError>),
    PageNumbers(Result<EngineOutput<PdfPagesOutputResult>, EngineError>),
    Protect(Result<EngineOutput<PdfProtectResult>, EngineError>),
    Unlock(Result<EngineOutput<PdfBasicOutputResult>, EngineError>),
    Redact(Result<EngineOutput<PdfRedactResult>, EngineError>),
}

#[derive(Default)]
struct ConvertState {
    input_path: String,
    output_path: String,
    pdf_target: PdfConvertTarget,
    pdf_target_manual_for: Option<PathBuf>,
    last_inspect_requested: Option<PathBuf>,
    docx_con_tablas_stream: bool,
    docx_sin_limpiar_vinetas: bool,
    pptx_invertir_rotacion_img: bool,
    xlsx_una_hoja: bool,
    office_motor: OfficeEngineMode,
    inspecting: bool,
    inspect_result: Option<PdfInspectResult>,
    inspect_error: Option<String>,
}

impl ConvertState {
    fn apply_inspect_recommendation(&mut self, path: &Path, result: &PdfInspectResult) {
        if result.cifrado || self.pdf_target_manual_for.as_deref() == Some(path) {
            return;
        }
        if result.recomendado.eq_ignore_ascii_case("pptx") {
            self.pdf_target = PdfConvertTarget::Pptx;
        } else if result.recomendado.eq_ignore_ascii_case("docx") {
            self.pdf_target = PdfConvertTarget::Docx;
        }
    }
}

impl Default for PdfConvertTarget {
    fn default() -> Self {
        Self::Docx
    }
}

struct OrganizeState {
    active_tool: OrganizeTool,
    merge_files: Vec<PathBuf>,
    merge_selected: Option<usize>,
    merge_output: String,

    split_pdf: String,
    split_pages: String,
    split_per_page: bool,
    split_output: String,

    replace_base: String,
    replace_page: u32,
    replace_with: String,
    replace_src_page: u32,
    replace_output: String,

    rotate_pdf: String,
    rotate_degrees: RotateDegrees,
    rotate_pages: String,
    rotate_output: String,

    to_img_pdf: String,
    to_img_pages: String,
    to_img_format: ImageFormatOption,
    to_img_dpi: u32,
    to_img_output_dir: String,

    from_img_files: Vec<PathBuf>,
    from_img_selected: Option<usize>,
    from_img_output: String,
}

impl Default for OrganizeState {
    fn default() -> Self {
        Self {
            active_tool: OrganizeTool::Merge,
            merge_files: Vec::new(),
            merge_selected: None,
            merge_output: String::new(),
            split_pdf: String::new(),
            split_pages: "1-3,5".to_string(),
            split_per_page: false,
            split_output: String::new(),
            replace_base: String::new(),
            replace_page: 1,
            replace_with: String::new(),
            replace_src_page: 1,
            replace_output: String::new(),
            rotate_pdf: String::new(),
            rotate_degrees: RotateDegrees::Deg90,
            rotate_pages: "all".to_string(),
            rotate_output: String::new(),
            to_img_pdf: String::new(),
            to_img_pages: "all".to_string(),
            to_img_format: ImageFormatOption::Png,
            to_img_dpi: 150,
            to_img_output_dir: String::new(),
            from_img_files: Vec::new(),
            from_img_selected: None,
            from_img_output: String::new(),
        }
    }
}

struct SecurityState {
    active_tool: SecurityTool,

    compress_pdf: String,
    compress_mode: CompressMode,
    compress_max_px: u32,
    compress_quality: u8,
    compress_clean_meta: bool,
    compress_output: String,
    last_compress_stats: Option<PdfCompressResult>,

    sign_pdf: String,
    sign_image: String,
    sign_pages: String,
    sign_pos_x: f32,
    sign_pos_y: f32,
    sign_width_pct: f32,
    sign_remove_bg: bool,
    sign_threshold: u8,
    sign_output: String,

    wm_pdf: String,
    wm_text: String,
    wm_pages: String,
    wm_size: f32,
    wm_angle: f32,
    wm_opacity: f32,
    wm_output: String,

    num_pdf: String,
    num_pos: PageNumberPosition,
    num_format: String,
    num_from: u32,
    num_size: f32,
    num_output: String,

    sec_mode: ProtectAction,
    sec_pdf: String,
    sec_password: String,
    sec_owner_password: String,
    sec_show_password: bool,
    sec_output: String,

    redact_pdf: String,
    redact_term_input: String,
    redact_terms: Vec<String>,
    redact_clean_meta: bool,
    redact_output: String,
}

impl Default for SecurityState {
    fn default() -> Self {
        Self {
            active_tool: SecurityTool::Compress,
            compress_pdf: String::new(),
            compress_mode: CompressMode::Balanced,
            compress_max_px: 1600,
            compress_quality: 78,
            compress_clean_meta: true,
            compress_output: String::new(),
            last_compress_stats: None,

            sign_pdf: String::new(),
            sign_image: String::new(),
            sign_pages: "1".to_string(),
            sign_pos_x: 0.68,
            sign_pos_y: 0.80,
            sign_width_pct: 0.22,
            sign_remove_bg: true,
            sign_threshold: 215,
            sign_output: String::new(),

            wm_pdf: String::new(),
            wm_text: "CONFIDENCIAL".to_string(),
            wm_pages: "all".to_string(),
            wm_size: 44.0,
            wm_angle: 45.0,
            wm_opacity: 0.22,
            wm_output: String::new(),

            num_pdf: String::new(),
            num_pos: PageNumberPosition::Der,
            num_format: "{n} / {total}".to_string(),
            num_from: 1,
            num_size: 9.5,
            num_output: String::new(),

            sec_mode: ProtectAction::Protect,
            sec_pdf: String::new(),
            sec_password: String::new(),
            sec_owner_password: String::new(),
            sec_show_password: false,
            sec_output: String::new(),

            redact_pdf: String::new(),
            redact_term_input: String::new(),
            redact_terms: Vec::new(),
            redact_clean_meta: true,
            redact_output: String::new(),
        }
    }
}

struct OutputStatus {
    is_error: bool,
    summary: String,
    report_and_logs: String,
    open_file_target: Option<PathBuf>,
    open_folder_target: Option<PathBuf>,
}

impl Default for OutputStatus {
    fn default() -> Self {
        Self {
            is_error: false,
            summary: "Listo. Arrastra un documento o selecciona un archivo para comenzar.".to_string(),
            report_and_logs: String::new(),
            open_file_target: None,
            open_folder_target: None,
        }
    }
}

struct DocBridgeApp {
    config: UserConfig,
    env: DetectedEnvironment,
    health: Option<HealthReport>,
    health_error: Option<String>,
    health_checking: bool,
    health_generation: u64,

    show_settings: bool,
    settings_python_draft: String,
    settings_engine_draft: String,
    settings_feedback: Option<String>,

    active_tab: MainTab,
    busy_task: Option<String>,

    convert: ConvertState,
    organize: OrganizeState,
    security: SecurityState,
    output: OutputStatus,

    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
}

impl DocBridgeApp {
    fn new(ctx: &egui::Context) -> Self {
        apply_theme(ctx);
        let config = load_config();
        let env = detect_environment(&config);
        let (tx, rx) = mpsc::channel();

        let mut app = Self {
            settings_python_draft: config
                .python_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            settings_engine_draft: config
                .engine_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            config,
            env,
            health: None,
            health_error: None,
            health_checking: false,
            health_generation: 0,
            show_settings: false,
            settings_feedback: None,
            active_tab: MainTab::Convertir,
            busy_task: None,
            convert: ConvertState::default(),
            organize: OrganizeState::default(),
            security: SecurityState::default(),
            output: OutputStatus::default(),
            tx,
            rx,
        };

        app.trigger_health_check(ctx);
        app
    }

    fn runner(&self) -> Result<EngineRunner, String> {
        let python = self.env.python_path.clone().ok_or_else(|| {
            "No se encontró python.exe. Configúralo en Ajustes (icono de engranaje).".to_string()
        })?;
        let engine = self.env.engine_path.clone().ok_or_else(|| {
            "No se encontró docbridge_engine.py. Configúralo en Ajustes.".to_string()
        })?;
        Ok(EngineRunner::new(python, engine))
    }

    fn trigger_health_check(&mut self, ctx: &egui::Context) {
        self.env = detect_environment(&self.config);
        self.health_generation += 1;
        let gen = self.health_generation;

        let Ok(runner) = self.runner() else {
            self.health = None;
            self.health_checking = false;
            self.health_error = Some(
                "Falta configurar Python o docbridge_engine.py para verificar el entorno."
                    .to_string(),
            );
            return;
        };

        self.health_checking = true;
        self.health_error = None;
        let tx = self.tx.clone();
        let repaint = ctx.clone();

        thread::spawn(move || {
            let result = runner.health();
            let _ = tx.send(WorkerEvent::Health {
                generation: gen,
                result,
            });
            repaint.request_repaint();
        });
    }

    fn trigger_pdf_inspect(&mut self, ctx: &egui::Context, pdf_path: PathBuf) {
        let Ok(runner) = self.runner() else {
            return;
        };
        self.convert.last_inspect_requested = Some(pdf_path.clone());
        self.convert.inspecting = true;
        self.convert.inspect_error = None;
        self.convert.inspect_result = None;

        let tx = self.tx.clone();
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = runner.pdf_inspect(&pdf_path);
            let _ = tx.send(WorkerEvent::Inspect {
                path: pdf_path,
                result,
            });
            repaint.request_repaint();
        });
    }

    fn spawn_task<F>(&mut self, ctx: &egui::Context, label: impl Into<String>, job: F)
    where
        F: FnOnce(EngineRunner) -> WorkerEvent + Send + 'static,
    {
        if self.busy_task.is_some() {
            return;
        }
        let runner = match self.runner() {
            Ok(r) => r,
            Err(msg) => {
                self.output = OutputStatus {
                    is_error: true,
                    summary: msg,
                    report_and_logs: String::new(),
                    open_file_target: None,
                    open_folder_target: None,
                };
                return;
            }
        };

        self.busy_task = Some(label.into());
        let tx = self.tx.clone();
        let repaint = ctx.clone();
        thread::spawn(move || {
            let event = job(runner);
            let _ = tx.send(event);
            repaint.request_repaint();
        });
    }

    fn poll_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                WorkerEvent::Health { generation, result } => {
                    if generation != self.health_generation {
                        continue;
                    }
                    self.health_checking = false;
                    match result {
                        Ok(out) => {
                            self.health = Some(out.data);
                            self.health_error = None;
                        }
                        Err(err) => {
                            self.health = None;
                            self.health_error = Some(format_engine_error(&err));
                        }
                    }
                }
                WorkerEvent::Inspect { path, result } => {
                    let current = PathBuf::from(self.convert.input_path.trim());
                    if current != path {
                        continue;
                    }
                    self.convert.inspecting = false;
                    match result {
                        Ok(out) => {
                            self.convert.apply_inspect_recommendation(&path, &out.data);
                            self.convert.inspect_result = Some(out.data);
                            self.convert.inspect_error = None;
                        }
                        Err(err) => {
                            self.convert.inspect_result = None;
                            self.convert.inspect_error = Some(err.message);
                        }
                    }
                }
                WorkerEvent::PdfToDocx(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            let report = combine_report_and_logs(&out.data.reporte, &out.stderr_log);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "PDF -> DOCX completado: {} ({})",
                                    file_name_or_full(&p),
                                    format_bytes(out.data.tamano_bytes)
                                ),
                                report_and_logs: report,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::PdfToPptx(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            let report = combine_report_and_logs(&out.data.reporte, &out.stderr_log);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "PDF -> PPTX completado: {} ({})",
                                    file_name_or_full(&p),
                                    format_bytes(out.data.tamano_bytes)
                                ),
                                report_and_logs: report,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::PdfToXlsx(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            let report = combine_report_and_logs(&out.data.reporte, &out.stderr_log);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "PDF -> XLSX completado: {} tablas en {} ({})",
                                    out.data.tablas_extraidas,
                                    file_name_or_full(&p),
                                    format_bytes(out.data.tamano_bytes)
                                ),
                                report_and_logs: report,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::OfficeToPdf(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            let mut log_parts = Vec::new();
                            log_parts.push(format!("Motor utilizado: {}", out.data.motor));
                            log_parts.push(format!(
                                "Tamaño resultante: {}",
                                format_bytes(out.data.tamano_bytes)
                            ));
                            if !out.data.advertencias.is_empty() {
                                log_parts.push("Advertencias:".to_string());
                                for adv in &out.data.advertencias {
                                    log_parts.push(format!("- {adv}"));
                                }
                            }
                            if !out.stderr_log.trim().is_empty() {
                                log_parts.push(String::new());
                                log_parts.push("=== Registro del proceso ===".to_string());
                                log_parts.push(out.stderr_log);
                            }
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "Office -> PDF ({}) completado: {} ({})",
                                    out.data.motor,
                                    file_name_or_full(&p),
                                    format_bytes(out.data.tamano_bytes)
                                ),
                                report_and_logs: log_parts.join("\n"),
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::Merge(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "Unidos {} PDFs ({} páginas) en {} ({})",
                                    out.data.archivos,
                                    out.data.paginas,
                                    file_name_or_full(&p),
                                    format_bytes(out.data.tamano_bytes)
                                ),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::Split(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let first = out.data.salidas.first().map(PathBuf::from);
                            let folder = if out.data.salidas.len() > 1 {
                                first.as_ref().and_then(|p| p.parent().map(Path::to_path_buf))
                            } else {
                                first.clone()
                            };
                            let mut log = out.data.salidas.join("\n");
                            if !out.stderr_log.trim().is_empty() {
                                log.push_str("\n\n");
                                log.push_str(&out.stderr_log);
                            }
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "PDF dividido: {} página(s) extraída(s) en {} archivo(s).",
                                    out.data.paginas_extraidas,
                                    out.data.salidas.len()
                                ),
                                report_and_logs: log,
                                open_file_target: first,
                                open_folder_target: folder,
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::Replace(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "Página {} reemplazada -> {} ({})",
                                    out.data.pagina_reemplazada,
                                    file_name_or_full(&p),
                                    format_bytes(out.data.tamano_bytes)
                                ),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::Rotate(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "Rotadas {} página(s) ({}°) -> {}",
                                    out.data.paginas_rotadas,
                                    out.data.grados,
                                    file_name_or_full(&p)
                                ),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::ToImages(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let first = out.data.salidas.first().map(PathBuf::from);
                            let folder = first
                                .as_ref()
                                .and_then(|p| p.parent().map(Path::to_path_buf))
                                .or_else(|| {
                                    let d = self.organize.to_img_output_dir.trim();
                                    (!d.is_empty()).then(|| PathBuf::from(d))
                                });
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "Exportadas {} imagen(es) correctamente.",
                                    out.data.cantidad
                                ),
                                report_and_logs: out.data.salidas.join("\n"),
                                open_file_target: first,
                                open_folder_target: folder,
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::FromImages(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "PDF creado desde {} imagen(es): {} ({})",
                                    out.data.paginas,
                                    file_name_or_full(&p),
                                    format_bytes(out.data.tamano_bytes)
                                ),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::Compress(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.security.last_compress_stats = Some(out.data.clone());
                            let summary = format!(
                                "Comprimido ({}) de {} a {} ({:.1}% ahorrado, {} img recomprimidas)",
                                out.data.modo,
                                format_bytes(out.data.antes_bytes),
                                format_bytes(out.data.despues_bytes),
                                out.data.ahorro_pct,
                                out.data.imagenes_recomp
                            );
                            self.output = OutputStatus {
                                is_error: false,
                                summary,
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::StampSign(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "Firma estampada en {} página(s) (fondo quitado: {}) -> {}",
                                    out.data.paginas,
                                    if out.data.fondo_eliminado { "Sí" } else { "No" },
                                    file_name_or_full(&p)
                                ),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::Watermark(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "Marca de agua aplicada en {} página(s) -> {}",
                                    out.data.paginas,
                                    file_name_or_full(&p)
                                ),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::PageNumbers(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "Numeración aplicada ({} páginas) -> {}",
                                    out.data.paginas,
                                    file_name_or_full(&p)
                                ),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::Protect(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "PDF protegido ({}) -> {}",
                                    out.data.cifrado,
                                    file_name_or_full(&p)
                                ),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::Unlock(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!("PDF desbloqueado -> {}", file_name_or_full(&p)),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
                WorkerEvent::Redact(res) => {
                    self.busy_task = None;
                    match res {
                        Ok(out) => {
                            let p = PathBuf::from(&out.data.salida);
                            self.output = OutputStatus {
                                is_error: false,
                                summary: format!(
                                    "Censura aplicada: {} zona(s) eliminada(s), metadatos borrados: {} -> {}",
                                    out.data.zonas_eliminadas,
                                    if out.data.metadatos_borrados { "Sí" } else { "No" },
                                    file_name_or_full(&p)
                                ),
                                report_and_logs: out.stderr_log,
                                open_file_target: Some(p.clone()),
                                open_folder_target: Some(p),
                            };
                        }
                        Err(err) => self.set_error_output(&err),
                    }
                }
            }
        }
    }

    fn set_error_output(&mut self, err: &EngineError) {
        self.output = OutputStatus {
            is_error: true,
            summary: err.message.clone(),
            report_and_logs: format_engine_error(err),
            open_file_target: None,
            open_folder_target: None,
        };
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = dropped.into_iter().filter_map(|f| f.path).collect();
        if paths.is_empty() {
            return;
        }

        match self.active_tab {
            MainTab::Convertir => {
                if let Some(first) = paths
                    .iter()
                    .find(|p| is_pdf_file(p) || is_office_file(p))
                    .cloned()
                {
                    self.set_convert_input(ctx, first);
                }
            }
            MainTab::Organizar => match self.organize.active_tool {
                OrganizeTool::Merge => {
                    let pdfs: Vec<PathBuf> = paths.into_iter().filter(|p| is_pdf_file(p)).collect();
                    if !pdfs.is_empty() {
                        self.add_merge_files(pdfs);
                    }
                }
                OrganizeTool::Split => {
                    if let Some(pdf) = paths.into_iter().find(|p| is_pdf_file(p)) {
                        self.set_split_pdf(pdf);
                    }
                }
                OrganizeTool::Replace => {
                    let pdfs: Vec<PathBuf> = paths.into_iter().filter(|p| is_pdf_file(p)).collect();
                    for pdf in pdfs {
                        if self.organize.replace_base.trim().is_empty() {
                            self.set_replace_base(pdf);
                        } else {
                            self.organize.replace_with = pdf.display().to_string();
                        }
                    }
                }
                OrganizeTool::Rotate => {
                    if let Some(pdf) = paths.into_iter().find(|p| is_pdf_file(p)) {
                        self.set_rotate_pdf(pdf);
                    }
                }
                OrganizeTool::ToImages => {
                    if let Some(pdf) = paths.into_iter().find(|p| is_pdf_file(p)) {
                        self.set_to_images_pdf(pdf);
                    }
                }
                OrganizeTool::FromImages => {
                    let imgs: Vec<PathBuf> =
                        paths.into_iter().filter(|p| is_image_file(p)).collect();
                    if !imgs.is_empty() {
                        self.add_from_images(imgs);
                    }
                }
            },
            MainTab::Seguridad => match self.security.active_tool {
                SecurityTool::Compress => {
                    if let Some(pdf) = paths.into_iter().find(|p| is_pdf_file(p)) {
                        self.set_compress_pdf(pdf);
                    }
                }
                SecurityTool::StampSign => {
                    for p in paths {
                        if is_pdf_file(&p) {
                            self.set_sign_pdf(p);
                        } else if is_image_file(&p) {
                            self.security.sign_image = p.display().to_string();
                        }
                    }
                }
                SecurityTool::Watermark => {
                    if let Some(pdf) = paths.into_iter().find(|p| is_pdf_file(p)) {
                        self.set_wm_pdf(pdf);
                    }
                }
                SecurityTool::PageNumbers => {
                    if let Some(pdf) = paths.into_iter().find(|p| is_pdf_file(p)) {
                        self.set_num_pdf(pdf);
                    }
                }
                SecurityTool::ProtectUnlock => {
                    if let Some(pdf) = paths.into_iter().find(|p| is_pdf_file(p)) {
                        self.set_sec_pdf(pdf);
                    }
                }
                SecurityTool::Redact => {
                    if let Some(pdf) = paths.into_iter().find(|p| is_pdf_file(p)) {
                        self.set_redact_pdf(pdf);
                    }
                }
            },
        }
    }

    fn set_convert_input(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.convert.last_inspect_requested.as_deref() != Some(path.as_path()) {
            self.convert.pdf_target_manual_for = None;
        }
        self.convert.input_path = path.display().to_string();
        self.convert.inspect_result = None;
        self.convert.inspect_error = None;
        self.convert.inspecting = false;
        if is_pdf_file(&path) {
            self.trigger_pdf_inspect(ctx, path);
        } else {
            self.convert.last_inspect_requested = None;
        }
    }

    fn add_merge_files(&mut self, files: Vec<PathBuf>) {
        if self.organize.merge_output.trim().is_empty() {
            if let Some(first) = files.first() {
                self.organize.merge_output =
                    suggested_sibling_pdf(first, "_unido").display().to_string();
            }
        }
        self.organize.merge_files.extend(files);
    }

    fn set_split_pdf(&mut self, path: PathBuf) {
        self.organize.split_pdf = path.display().to_string();
        if self.organize.split_per_page {
            self.organize.split_output =
                suggested_sibling_dir(&path, "_paginas").display().to_string();
        } else {
            self.organize.split_output =
                suggested_sibling_pdf(&path, "_extraido").display().to_string();
        }
    }

    fn set_replace_base(&mut self, path: PathBuf) {
        self.organize.replace_base = path.display().to_string();
        self.organize.replace_output =
            suggested_sibling_pdf(&path, "_reemplazado").display().to_string();
    }

    fn set_rotate_pdf(&mut self, path: PathBuf) {
        self.organize.rotate_pdf = path.display().to_string();
        self.organize.rotate_output =
            suggested_sibling_pdf(&path, "_rotado").display().to_string();
    }

    fn set_to_images_pdf(&mut self, path: PathBuf) {
        self.organize.to_img_pdf = path.display().to_string();
        self.organize.to_img_output_dir =
            suggested_sibling_dir(&path, "_imagenes").display().to_string();
    }

    fn add_from_images(&mut self, files: Vec<PathBuf>) {
        if self.organize.from_img_output.trim().is_empty() {
            if let Some(first) = files.first() {
                self.organize.from_img_output =
                    suggested_sibling_pdf(first, "_imagenes").display().to_string();
            }
        }
        self.organize.from_img_files.extend(files);
    }

    fn set_compress_pdf(&mut self, path: PathBuf) {
        self.security.compress_pdf = path.display().to_string();
        self.security.compress_output =
            suggested_sibling_pdf(&path, "_comprimido").display().to_string();
        self.security.last_compress_stats = None;
    }

    fn set_sign_pdf(&mut self, path: PathBuf) {
        self.security.sign_pdf = path.display().to_string();
        self.security.sign_output =
            suggested_sibling_pdf(&path, "_firmado").display().to_string();
    }

    fn set_wm_pdf(&mut self, path: PathBuf) {
        self.security.wm_pdf = path.display().to_string();
        self.security.wm_output = suggested_sibling_pdf(&path, "_marca").display().to_string();
    }

    fn set_num_pdf(&mut self, path: PathBuf) {
        self.security.num_pdf = path.display().to_string();
        self.security.num_output =
            suggested_sibling_pdf(&path, "_numerado").display().to_string();
    }

    fn set_sec_pdf(&mut self, path: PathBuf) {
        self.security.sec_pdf = path.display().to_string();
        let suffix = match self.security.sec_mode {
            ProtectAction::Protect => "_protegido",
            ProtectAction::Unlock => "_desbloqueado",
        };
        self.security.sec_output = suggested_sibling_pdf(&path, suffix).display().to_string();
    }

    fn set_redact_pdf(&mut self, path: PathBuf) {
        self.security.redact_pdf = path.display().to_string();
        self.security.redact_output =
            suggested_sibling_pdf(&path, "_censurado").display().to_string();
    }
}

impl eframe::App for DocBridgeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();
        self.handle_dropped_files(ctx);

        self.draw_top_bar(ctx);
        self.draw_bottom_output_panel(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(BG).inner_margin(Margin::same(12)))
            .show(ctx, |ui| {
                self.draw_tabs_bar(ui);
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match self.active_tab {
                            MainTab::Convertir => self.draw_convert_tab(ctx, ui),
                            MainTab::Organizar => self.draw_organize_tab(ctx, ui),
                            MainTab::Seguridad => self.draw_security_tab(ctx, ui),
                        }
                        ui.add_space(12.0);
                    });
            });

        if self.show_settings {
            self.draw_settings_modal(ctx);
        }

        // Indicador visual cuando se arrastran archivos sobre la ventana.
        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering_files {
            egui::Area::new(egui::Id::new("drop_overlay"))
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    egui::Frame::default()
                        .fill(Color32::from_rgba_unmultiplied(14, 19, 25, 235))
                        .stroke(Stroke::new(2.0_f32, ACCENT))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(28, 18))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Suelta el archivo aquí para cargarlo en DocBridge")
                                    .size(16.0)
                                    .strong()
                                    .color(ACCENT),
                            );
                        });
                });
        }
    }
}

impl DocBridgeApp {
    fn draw_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_status_bar")
            .frame(
                egui::Frame::default()
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("DocBridge")
                            .size(17.0)
                            .strong()
                            .color(ACCENT),
                    );
                    badge(ui, "Local · Sin nube", ACCENT, ACCENT_SOFT);

                    // Aviso discreto solo cuando falta algún motor o falló la verificación.
                    if self.env.python_path.is_none() || self.env.engine_path.is_none() {
                        badge(ui, "Motor local no configurado", WARNING, WARNING_BG)
                            .on_hover_text("Abre Ajustes para seleccionar Python o el motor local.");
                    } else if let Some(err) = &self.health_error {
                        badge(ui, "No se pudo verificar el motor", DANGER, DANGER_BG)
                            .on_hover_text(err);
                    } else if let Some(h) = &self.health {
                        if !h.listo_pdf_core || !h.listo_docx || !h.listo_pptx || !h.listo_xlsx {
                            let mut faltantes = Vec::new();
                            if !h.listo_pdf_core {
                                faltantes.push("utilidades PDF");
                            }
                            if !h.listo_docx {
                                faltantes.push("DOCX");
                            }
                            if !h.listo_pptx {
                                faltantes.push("PPTX");
                            }
                            if !h.listo_xlsx {
                                faltantes.push("XLSX");
                            }
                            badge(
                                ui,
                                &format!("Falta soporte para: {}", faltantes.join(", ")),
                                WARNING,
                                WARNING_BG,
                            )
                            .on_hover_text("Revisa los paquetes instalados en el entorno configurado en Ajustes.");
                        } else if !h.office.office_disponible && !h.office.libreoffice_disponible {
                            badge(ui, "Falta motor Office/LibreOffice", WARNING, WARNING_BG)
                                .on_hover_text("Para convertir Word, PowerPoint o Excel a PDF se necesita Microsoft Office o LibreOffice instalado.");
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Ajustes").clicked() {
                            self.settings_python_draft = self
                                .config
                                .python_path
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();
                            self.settings_engine_draft = self
                                .config
                                .engine_path
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();
                            self.settings_feedback = None;
                            self.show_settings = true;
                        }
                        let recheck_btn = ui.add_enabled(
                            !self.health_checking,
                            egui::Button::new("Re-verificar"),
                        );
                        if recheck_btn.clicked() {
                            self.trigger_health_check(ctx);
                        }
                        if self.health_checking || self.busy_task.is_some() {
                            ui.spinner();
                            if let Some(task) = &self.busy_task {
                                ui.label(RichText::new(task).color(ACCENT).size(12.0));
                            }
                        }
                    });
                });
            });
    }

    fn draw_tabs_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            tab_button(ui, &mut self.active_tab, MainTab::Convertir, "1. Convertir");
            tab_button(
                ui,
                &mut self.active_tab,
                MainTab::Organizar,
                "2. Organizar PDF",
            );
            tab_button(
                ui,
                &mut self.active_tab,
                MainTab::Seguridad,
                "3. Comprimir / Firmar / Seguridad",
            );
        });
    }

    fn draw_bottom_output_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("output_audit_panel")
            .resizable(true)
            .default_height(145.0)
            .min_height(105.0)
            .frame(
                egui::Frame::default()
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (dot_color, title) = if self.output.is_error {
                        (DANGER, "Error")
                    } else {
                        (SUCCESS, "Estado / Auditoría")
                    };
                    ui.label(RichText::new(title).strong().color(dot_color));
                    ui.label(RichText::new(&self.output.summary).color(if self.output.is_error {
                        DANGER
                    } else {
                        TEXT
                    }));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let folder_enabled = self
                            .output
                            .open_folder_target
                            .as_ref()
                            .is_some_and(|p| p.exists() || p.parent().is_some_and(|d| d.is_dir()));
                        if ui
                            .add_enabled(folder_enabled, egui::Button::new("Abrir carpeta"))
                            .clicked()
                        {
                            if let Some(target) = &self.output.open_folder_target {
                                if let Err(e) = open_containing_folder(target) {
                                    self.output.is_error = true;
                                    self.output.summary = e;
                                }
                            }
                        }

                        let file_enabled = self
                            .output
                            .open_file_target
                            .as_ref()
                            .is_some_and(|p| p.is_file());
                        if ui
                            .add_enabled(file_enabled, egui::Button::new("Abrir archivo"))
                            .clicked()
                        {
                            if let Some(target) = &self.output.open_file_target {
                                if let Err(e) = open_file(target) {
                                    self.output.is_error = true;
                                    self.output.summary = e;
                                }
                            }
                        }
                    });
                });

                ui.add_space(6.0);
                let log_text = if self.output.report_and_logs.is_empty() {
                    "Sin registros todavía."
                } else {
                    &self.output.report_and_logs
                };
                egui::Frame::default()
                    .fill(BG)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("bottom_log_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(log_text)
                                            .font(FontId::monospace(12.0))
                                            .color(if self.output.is_error { DANGER } else { TEXT }),
                                    )
                                    .selectable(true)
                                    .wrap(),
                                );
                            });
                    });
            });
    }

    fn draw_convert_tab(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let busy = self.busy_task.is_some();

        card_frame(ui, |ui| {
            section_heading(
                ui,
                "Archivo de entrada y destino",
                "Soporta PDF, Word, PowerPoint y Excel. Arrastra un archivo a la ventana.",
            );
            ui.add_space(6.0);

            egui::Grid::new("convert_paths_grid")
                .num_columns(3)
                .spacing([8.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Entrada:");
                    let resp = ui.add_sized(
                        [450.0, 26.0],
                        egui::TextEdit::singleline(&mut self.convert.input_path)
                            .hint_text("Selecciona o arrastra un .pdf, .docx, .pptx o .xlsx..."),
                    );
                    if resp.changed() || resp.lost_focus() {
                        let trimmed = self.convert.input_path.trim();
                        if trimmed.is_empty() {
                            self.convert.last_inspect_requested = None;
                            self.convert.pdf_target_manual_for = None;
                            self.convert.inspect_result = None;
                            self.convert.inspect_error = None;
                        } else {
                            let p = PathBuf::from(trimmed);
                            if is_pdf_file(&p) && p.is_file() {
                                if self.convert.last_inspect_requested.as_deref()
                                    != Some(p.as_path())
                                {
                                    self.convert.pdf_target_manual_for = None;
                                    self.trigger_pdf_inspect(ctx, p);
                                }
                            } else if !is_pdf_file(&p) {
                                self.convert.last_inspect_requested = None;
                                self.convert.pdf_target_manual_for = None;
                                self.convert.inspect_result = None;
                                self.convert.inspect_error = None;
                            }
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Elegir archivo...").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter(
                                    "Documentos",
                                    &[
                                        "pdf", "docx", "doc", "rtf", "odt", "pptx", "ppt", "odp",
                                        "xlsx", "xls", "ods",
                                    ],
                                )
                                .pick_file()
                            {
                                self.set_convert_input(ctx, p);
                            }
                        }
                        if is_pdf_file(Path::new(self.convert.input_path.trim()))
                            && ui
                                .add_enabled(
                                    !self.convert.inspecting,
                                    egui::Button::new("Inspeccionar"),
                                )
                                .clicked()
                        {
                            let p = PathBuf::from(self.convert.input_path.trim());
                            self.trigger_pdf_inspect(ctx, p);
                        }
                    });
                    ui.end_row();

                    ui.label("Salida (opcional):");
                    ui.add_sized(
                        [450.0, 26.0],
                        egui::TextEdit::singleline(&mut self.convert.output_path)
                            .hint_text("Vacío = junto al archivo original (o indica carpeta / ruta exacta)"),
                    );
                    ui.horizontal(|ui| {
                        if ui.button("Carpeta...").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.convert.output_path = dir.display().to_string();
                            }
                        }
                        if ui.button("Archivo...").clicked() {
                            if let Some(file) = rfd::FileDialog::new().save_file() {
                                self.convert.output_path = file.display().to_string();
                            }
                        }
                        if !self.convert.output_path.is_empty() && ui.button("Limpiar").clicked() {
                            self.convert.output_path.clear();
                        }
                    });
                    ui.end_row();
                });
        });

        ui.add_space(8.0);

        let input_trimmed = self.convert.input_path.trim().to_string();
        let input_path = PathBuf::from(&input_trimmed);
        let input_is_pdf = is_pdf_file(&input_path);
        let input_is_office = is_office_file(&input_path);

        if input_is_pdf {
            card_frame(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Diagnóstico automático del PDF").strong().color(TEXT));
                    if self.convert.inspecting {
                        ui.spinner();
                        ui.label(RichText::new("Analizando estructura del PDF...").color(ACCENT));
                    }
                });
                ui.add_space(4.0);

                if let Some(err) = &self.convert.inspect_error {
                    ui.label(RichText::new(format!("No se pudo inspeccionar: {err}")).color(DANGER));
                } else if let Some(info) = &self.convert.inspect_result {
                    if info.cifrado {
                        badge(
                            ui,
                            "PDF cifrado con contraseña — desbloquéalo primero en la pestaña Seguridad",
                            WARNING,
                            WARNING_BG,
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            metric_pill(ui, "Páginas", &info.paginas.to_string());
                            metric_pill(ui, "Orientación", &info.orientacion);
                            metric_pill(ui, "Escaneadas", &info.escaneadas.to_string());
                            metric_pill(ui, "Caracteres", &info.caracteres.to_string());
                            metric_pill(ui, "Imágenes", &info.imagenes.to_string());
                            metric_pill(ui, "Tablas (muestra)", &info.tablas_muestra.to_string());

                            let rec_label = if info.recomendado.eq_ignore_ascii_case("pptx") {
                                "Recomendado: PPTX (horizontal)"
                            } else {
                                "Recomendado: DOCX (vertical)"
                            };
                            badge(ui, rec_label, ACCENT, ACCENT_SOFT);
                        });
                    }
                } else if !self.convert.inspecting {
                    ui.label(
                        RichText::new("Selecciona un PDF válido para ver orientación, páginas escaneadas y formato sugerido.")
                            .color(MUTED),
                    );
                }
            });

            ui.add_space(8.0);

            card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Conversión PDF -> Office",
                    "Elige el formato destino y sus opciones.",
                );
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    let docx_clicked = ui
                        .selectable_value(
                            &mut self.convert.pdf_target,
                            PdfConvertTarget::Docx,
                            "Word (.docx)",
                        )
                        .clicked();
                    let pptx_clicked = ui
                        .selectable_value(
                            &mut self.convert.pdf_target,
                            PdfConvertTarget::Pptx,
                            "PowerPoint (.pptx)",
                        )
                        .clicked();
                    let xlsx_clicked = ui
                        .selectable_value(
                            &mut self.convert.pdf_target,
                            PdfConvertTarget::Xlsx,
                            "Excel (.xlsx — extraer tablas)",
                        )
                        .clicked();
                    if docx_clicked || pptx_clicked || xlsx_clicked {
                        self.convert.pdf_target_manual_for = Some(input_path.clone());
                    }
                });

                ui.add_space(6.0);
                match self.convert.pdf_target {
                    PdfConvertTarget::Docx => {
                        ui.checkbox(
                            &mut self.convert.docx_con_tablas_stream,
                            "Detectar tablas sin bordes",
                        );
                        ui.checkbox(
                            &mut self.convert.docx_sin_limpiar_vinetas,
                            "Mantener viñetas originales",
                        );
                    }
                    PdfConvertTarget::Pptx => {
                        ui.checkbox(
                            &mut self.convert.pptx_invertir_rotacion_img,
                            "Invertir rotación de imágenes (90° ↔ 270°)",
                        );
                    }
                    PdfConvertTarget::Xlsx => {
                        ui.checkbox(
                            &mut self.convert.xlsx_una_hoja,
                            "Combinar todas las tablas en una sola hoja",
                        );
                    }
                }

                ui.add_space(8.0);
                let can_run = !busy && input_path.is_file();
                let btn_text = match self.convert.pdf_target {
                    PdfConvertTarget::Docx => "Convertir PDF a DOCX",
                    PdfConvertTarget::Pptx => "Convertir PDF a PPTX",
                    PdfConvertTarget::Xlsx => "Extraer tablas a XLSX",
                };
                if primary_button(ui, can_run, btn_text).clicked() {
                    let out_opt = resolve_convert_output(
                        &input_path,
                        self.convert.output_path.trim(),
                        match self.convert.pdf_target {
                            PdfConvertTarget::Docx => "_convertido.docx",
                            PdfConvertTarget::Pptx => "_presentacion.pptx",
                            PdfConvertTarget::Xlsx => "_tablas.xlsx",
                        },
                    );
                    match self.convert.pdf_target {
                        PdfConvertTarget::Docx => {
                            let req = PdfToDocxRequest {
                                pdf: input_path,
                                salida: out_opt,
                                con_tablas_stream: self.convert.docx_con_tablas_stream,
                                sin_limpiar_vinetas: self.convert.docx_sin_limpiar_vinetas,
                            };
                            self.spawn_task(ctx, "Convirtiendo PDF a DOCX...", move |r| {
                                WorkerEvent::PdfToDocx(r.pdf_to_docx(&req))
                            });
                        }
                        PdfConvertTarget::Pptx => {
                            let req = PdfToPptxRequest {
                                pdf: input_path,
                                salida: out_opt,
                                invertir_rotacion_img: self.convert.pptx_invertir_rotacion_img,
                            };
                            self.spawn_task(ctx, "Convirtiendo PDF a PPTX...", move |r| {
                                WorkerEvent::PdfToPptx(r.pdf_to_pptx(&req))
                            });
                        }
                        PdfConvertTarget::Xlsx => {
                            let req = PdfToXlsxRequest {
                                pdf: input_path,
                                salida: out_opt,
                                una_hoja: self.convert.xlsx_una_hoja,
                            };
                            self.spawn_task(ctx, "Extrayendo tablas a XLSX...", move |r| {
                                WorkerEvent::PdfToXlsx(r.pdf_to_xlsx(&req))
                            });
                        }
                    }
                }
            });
        } else if input_is_office {
            card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Conversión Office -> PDF",
                    "Convierte documentos usando Microsoft Office o LibreOffice instalados en tu equipo.",
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label("Aplicación:");
                    egui::ComboBox::from_id_salt("office_motor_combo")
                        .selected_text(office_motor_ui_label(self.convert.office_motor))
                        .show_ui(ui, |ui| {
                            for mode in [
                                OfficeEngineMode::Auto,
                                OfficeEngineMode::Office,
                                OfficeEngineMode::LibreOffice,
                            ] {
                                ui.selectable_value(
                                    &mut self.convert.office_motor,
                                    mode,
                                    office_motor_ui_label(mode),
                                );
                            }
                        });
                });

                ui.add_space(10.0);
                let can_run = !busy && input_path.is_file();
                if primary_button(ui, can_run, "Convertir Office a PDF").clicked() {
                    let default_name = format!(
                        "{}.pdf",
                        input_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("documento")
                    );
                    let out_opt = resolve_convert_output_exact(
                        self.convert.output_path.trim(),
                        &default_name,
                    );
                    let req = OfficeToPdfRequest {
                        entrada: input_path,
                        salida: out_opt,
                        motor: self.convert.office_motor,
                    };
                    self.spawn_task(ctx, "Exportando documento Office a PDF...", move |r| {
                        WorkerEvent::OfficeToPdf(r.office_to_pdf(&req))
                    });
                }
            });
        } else {
            card_frame(ui, |ui| {
                ui.label(
                    RichText::new("Elige o arrastra un archivo .pdf, .docx, .pptx o .xlsx arriba para ver las opciones de conversión.")
                        .color(MUTED),
                );
            });
        }
    }

    fn draw_organize_tab(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let busy = self.busy_task.is_some();

        ui.horizontal_wrapped(|ui| {
            subtool_button(ui, &mut self.organize.active_tool, OrganizeTool::Merge, "Unir PDFs");
            subtool_button(ui, &mut self.organize.active_tool, OrganizeTool::Split, "Dividir");
            subtool_button(
                ui,
                &mut self.organize.active_tool,
                OrganizeTool::Replace,
                "Reemplazar página",
            );
            subtool_button(ui, &mut self.organize.active_tool, OrganizeTool::Rotate, "Rotar");
            subtool_button(
                ui,
                &mut self.organize.active_tool,
                OrganizeTool::ToImages,
                "PDF a imágenes",
            );
            subtool_button(
                ui,
                &mut self.organize.active_tool,
                OrganizeTool::FromImages,
                "Imágenes a PDF",
            );
        });

        ui.add_space(10.0);

        match self.organize.active_tool {
            OrganizeTool::Merge => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Unir varios PDFs en orden",
                    "Agrega o arrastra archivos PDF, ordénalos y genera un único documento.",
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    if ui.button("+ Agregar PDFs...").clicked() {
                        if let Some(files) = rfd::FileDialog::new()
                            .add_filter("PDF", &["pdf"])
                            .pick_files()
                        {
                            self.add_merge_files(files);
                        }
                    }
                    let sel = self.organize.merge_selected;
                    let can_up = sel.is_some_and(|idx| idx > 0 && idx < self.organize.merge_files.len());
                    if ui.add_enabled(can_up, egui::Button::new("Subir")).clicked() {
                        if let Some(idx) = sel {
                            self.organize.merge_files.swap(idx, idx - 1);
                            self.organize.merge_selected = Some(idx - 1);
                        }
                    }
                    let can_down = sel
                        .is_some_and(|idx| idx + 1 < self.organize.merge_files.len());
                    if ui.add_enabled(can_down, egui::Button::new("Bajar")).clicked() {
                        if let Some(idx) = sel {
                            self.organize.merge_files.swap(idx, idx + 1);
                            self.organize.merge_selected = Some(idx + 1);
                        }
                    }
                    let can_rm = sel.is_some_and(|idx| idx < self.organize.merge_files.len());
                    if ui.add_enabled(can_rm, egui::Button::new("Quitar")).clicked() {
                        if let Some(idx) = sel {
                            self.organize.merge_files.remove(idx);
                            self.organize.merge_selected = if self.organize.merge_files.is_empty() {
                                None
                            } else {
                                Some(idx.min(self.organize.merge_files.len() - 1))
                            };
                        }
                    }
                    if ui
                        .add_enabled(
                            !self.organize.merge_files.is_empty(),
                            egui::Button::new("Vaciar"),
                        )
                        .clicked()
                    {
                        self.organize.merge_files.clear();
                        self.organize.merge_selected = None;
                    }
                });

                ui.add_space(6.0);
                file_list_box(
                    ui,
                    "merge_list_scroll",
                    &self.organize.merge_files,
                    &mut self.organize.merge_selected,
                    "No hay PDFs añadidos. Usa '+ Agregar PDFs...' o arrastra archivos aquí.",
                );

                ui.add_space(8.0);
                output_pdf_row(ui, "PDF de salida:", &mut self.organize.merge_output);
                ui.add_space(8.0);

                let can_run = !busy
                    && !self.organize.merge_files.is_empty()
                    && !self.organize.merge_output.trim().is_empty();
                if primary_button(ui, can_run, "Unir PDFs").clicked() {
                    let req = PdfMergeRequest {
                        archivos: self.organize.merge_files.clone(),
                        salida: PathBuf::from(self.organize.merge_output.trim()),
                    };
                    self.spawn_task(ctx, "Uniendo PDFs...", move |r| {
                        WorkerEvent::Merge(r.pdf_merge(&req))
                    });
                }
            }),

            OrganizeTool::Split => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Dividir o extraer páginas de un PDF",
                    "Usa rangos como 1-3,5,8-10 o 'all', o genera un PDF individual por cada página.",
                );
                ui.add_space(6.0);

                if let Some(p) = input_pdf_row(ui, "PDF origen:", &mut self.organize.split_pdf) {
                    self.set_split_pdf(p);
                }

                ui.horizontal(|ui| {
                    ui.label("Páginas / rangos:");
                    ui.add_sized(
                        [220.0, 26.0],
                        egui::TextEdit::singleline(&mut self.organize.split_pages)
                            .hint_text("ej. 1-3,5 o all"),
                    );
                    if ui
                        .checkbox(
                            &mut self.organize.split_per_page,
                            "Un PDF por página",
                        )
                        .changed()
                    {
                        let p = PathBuf::from(self.organize.split_pdf.trim());
                        if p.is_file() {
                            if self.organize.split_per_page {
                                self.organize.split_output =
                                    suggested_sibling_dir(&p, "_paginas").display().to_string();
                            } else {
                                self.organize.split_output =
                                    suggested_sibling_pdf(&p, "_extraido").display().to_string();
                            }
                        }
                    }
                });

                ui.add_space(6.0);
                if self.organize.split_per_page {
                    output_folder_row(ui, "Carpeta destino:", &mut self.organize.split_output);
                } else {
                    output_pdf_row(ui, "PDF de salida:", &mut self.organize.split_output);
                }

                ui.add_space(8.0);
                let pdf_p = PathBuf::from(self.organize.split_pdf.trim());
                let can_run = !busy
                    && pdf_p.is_file()
                    && !self.organize.split_pages.trim().is_empty()
                    && !self.organize.split_output.trim().is_empty();
                if primary_button(ui, can_run, "Dividir PDF").clicked() {
                    let req = PdfSplitRequest {
                        pdf: pdf_p,
                        paginas: self.organize.split_pages.trim().to_string(),
                        salida: PathBuf::from(self.organize.split_output.trim()),
                        por_pagina: self.organize.split_per_page,
                    };
                    self.spawn_task(ctx, "Dividiendo PDF...", move |r| {
                        WorkerEvent::Split(r.pdf_split(&req))
                    });
                }
            }),

            OrganizeTool::Replace => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Reemplazar una página puntual",
                    "Sustituye una página del PDF base por una página específica de otro PDF.",
                );
                ui.add_space(6.0);

                if let Some(p) = input_pdf_row(ui, "PDF base:", &mut self.organize.replace_base) {
                    self.set_replace_base(p);
                }
                input_pdf_row(ui, "PDF nuevo:", &mut self.organize.replace_with);

                ui.horizontal(|ui| {
                    ui.label("Página destino a reemplazar:");
                    ui.add(egui::DragValue::new(&mut self.organize.replace_page).range(1..=9999));
                    ui.add_space(16.0);
                    ui.label("Página origen del PDF nuevo:");
                    ui.add(
                        egui::DragValue::new(&mut self.organize.replace_src_page).range(1..=9999),
                    );
                });

                ui.add_space(6.0);
                output_pdf_row(ui, "PDF de salida:", &mut self.organize.replace_output);
                ui.add_space(8.0);

                let base = PathBuf::from(self.organize.replace_base.trim());
                let con = PathBuf::from(self.organize.replace_with.trim());
                let can_run = !busy
                    && base.is_file()
                    && con.is_file()
                    && !self.organize.replace_output.trim().is_empty();
                if primary_button(ui, can_run, "Reemplazar página").clicked() {
                    let req = PdfReplaceRequest {
                        base,
                        pagina: self.organize.replace_page,
                        con,
                        pagina_origen: self.organize.replace_src_page,
                        salida: PathBuf::from(self.organize.replace_output.trim()),
                    };
                    self.spawn_task(ctx, "Reemplazando página...", move |r| {
                        WorkerEvent::Replace(r.pdf_replace(&req))
                    });
                }
            }),

            OrganizeTool::Rotate => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Rotar páginas de un PDF",
                    "Rota páginas seleccionadas en 90°, 180° o 270° en sentido horario.",
                );
                ui.add_space(6.0);

                if let Some(p) = input_pdf_row(ui, "PDF origen:", &mut self.organize.rotate_pdf) {
                    self.set_rotate_pdf(p);
                }

                ui.horizontal(|ui| {
                    ui.label("Ángulo:");
                    ui.selectable_value(
                        &mut self.organize.rotate_degrees,
                        RotateDegrees::Deg90,
                        "90°",
                    );
                    ui.selectable_value(
                        &mut self.organize.rotate_degrees,
                        RotateDegrees::Deg180,
                        "180°",
                    );
                    ui.selectable_value(
                        &mut self.organize.rotate_degrees,
                        RotateDegrees::Deg270,
                        "270°",
                    );
                    ui.add_space(16.0);
                    ui.label("Páginas / rangos:");
                    ui.add_sized(
                        [180.0, 26.0],
                        egui::TextEdit::singleline(&mut self.organize.rotate_pages)
                            .hint_text("all o 1-3,5"),
                    );
                });

                ui.add_space(6.0);
                output_pdf_row(ui, "PDF de salida:", &mut self.organize.rotate_output);
                ui.add_space(8.0);

                let pdf_p = PathBuf::from(self.organize.rotate_pdf.trim());
                let can_run = !busy
                    && pdf_p.is_file()
                    && !self.organize.rotate_pages.trim().is_empty()
                    && !self.organize.rotate_output.trim().is_empty();
                if primary_button(ui, can_run, "Rotar páginas").clicked() {
                    let req = PdfRotateRequest {
                        pdf: pdf_p,
                        grados: self.organize.rotate_degrees,
                        paginas: self.organize.rotate_pages.trim().to_string(),
                        salida: PathBuf::from(self.organize.rotate_output.trim()),
                    };
                    self.spawn_task(ctx, "Rotando páginas...", move |r| {
                        WorkerEvent::Rotate(r.pdf_rotate(&req))
                    });
                }
            }),

            OrganizeTool::ToImages => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Exportar páginas de PDF a imágenes",
                    "Renderiza las páginas seleccionadas como archivos PNG o JPG con el DPI elegido.",
                );
                ui.add_space(6.0);

                if let Some(p) = input_pdf_row(ui, "PDF origen:", &mut self.organize.to_img_pdf) {
                    self.set_to_images_pdf(p);
                }

                ui.horizontal(|ui| {
                    ui.label("Formato:");
                    ui.selectable_value(
                        &mut self.organize.to_img_format,
                        ImageFormatOption::Png,
                        "PNG",
                    );
                    ui.selectable_value(
                        &mut self.organize.to_img_format,
                        ImageFormatOption::Jpg,
                        "JPG",
                    );
                    ui.add_space(12.0);
                    ui.label("DPI:");
                    ui.add(egui::DragValue::new(&mut self.organize.to_img_dpi).range(72..=600));
                    ui.add_space(12.0);
                    ui.label("Páginas:");
                    ui.add_sized(
                        [150.0, 26.0],
                        egui::TextEdit::singleline(&mut self.organize.to_img_pages)
                            .hint_text("all o 1-3"),
                    );
                });

                ui.add_space(6.0);
                output_folder_row(ui, "Carpeta destino:", &mut self.organize.to_img_output_dir);
                ui.add_space(8.0);

                let pdf_p = PathBuf::from(self.organize.to_img_pdf.trim());
                let can_run = !busy
                    && pdf_p.is_file()
                    && !self.organize.to_img_pages.trim().is_empty()
                    && !self.organize.to_img_output_dir.trim().is_empty();
                if primary_button(ui, can_run, "Exportar imágenes").clicked() {
                    let req = PdfToImagesRequest {
                        pdf: pdf_p,
                        salida: PathBuf::from(self.organize.to_img_output_dir.trim()),
                        paginas: self.organize.to_img_pages.trim().to_string(),
                        formato: self.organize.to_img_format,
                        dpi: self.organize.to_img_dpi,
                    };
                    self.spawn_task(ctx, "Exportando PDF a imágenes...", move |r| {
                        WorkerEvent::ToImages(r.pdf_to_images(&req))
                    });
                }
            }),

            OrganizeTool::FromImages => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Crear un PDF desde imágenes",
                    "Combina imágenes PNG o JPG en orden en un solo documento PDF.",
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    if ui.button("+ Agregar imágenes...").clicked() {
                        if let Some(files) = rfd::FileDialog::new()
                            .add_filter("Imágenes", &["png", "jpg", "jpeg", "bmp", "webp"])
                            .pick_files()
                        {
                            self.add_from_images(files);
                        }
                    }
                    let sel = self.organize.from_img_selected;
                    let can_up =
                        sel.is_some_and(|idx| idx > 0 && idx < self.organize.from_img_files.len());
                    if ui.add_enabled(can_up, egui::Button::new("Subir")).clicked() {
                        if let Some(idx) = sel {
                            self.organize.from_img_files.swap(idx, idx - 1);
                            self.organize.from_img_selected = Some(idx - 1);
                        }
                    }
                    let can_down =
                        sel.is_some_and(|idx| idx + 1 < self.organize.from_img_files.len());
                    if ui.add_enabled(can_down, egui::Button::new("Bajar")).clicked() {
                        if let Some(idx) = sel {
                            self.organize.from_img_files.swap(idx, idx + 1);
                            self.organize.from_img_selected = Some(idx + 1);
                        }
                    }
                    let can_rm =
                        sel.is_some_and(|idx| idx < self.organize.from_img_files.len());
                    if ui.add_enabled(can_rm, egui::Button::new("Quitar")).clicked() {
                        if let Some(idx) = sel {
                            self.organize.from_img_files.remove(idx);
                            self.organize.from_img_selected =
                                if self.organize.from_img_files.is_empty() {
                                    None
                                } else {
                                    Some(idx.min(self.organize.from_img_files.len() - 1))
                                };
                        }
                    }
                    if ui
                        .add_enabled(
                            !self.organize.from_img_files.is_empty(),
                            egui::Button::new("Vaciar"),
                        )
                        .clicked()
                    {
                        self.organize.from_img_files.clear();
                        self.organize.from_img_selected = None;
                    }
                });

                ui.add_space(6.0);
                file_list_box(
                    ui,
                    "from_img_list_scroll",
                    &self.organize.from_img_files,
                    &mut self.organize.from_img_selected,
                    "No hay imágenes añadidas. Usa '+ Agregar imágenes...' o arrastra PNG/JPG aquí.",
                );

                ui.add_space(8.0);
                output_pdf_row(ui, "PDF de salida:", &mut self.organize.from_img_output);
                ui.add_space(8.0);

                let can_run = !busy
                    && !self.organize.from_img_files.is_empty()
                    && !self.organize.from_img_output.trim().is_empty();
                if primary_button(ui, can_run, "Crear PDF").clicked() {
                    let req = PdfFromImagesRequest {
                        imagenes: self.organize.from_img_files.clone(),
                        salida: PathBuf::from(self.organize.from_img_output.trim()),
                    };
                    self.spawn_task(ctx, "Creando PDF desde imágenes...", move |r| {
                        WorkerEvent::FromImages(r.pdf_from_images(&req))
                    });
                }
            }),
        }
    }

    fn draw_security_tab(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let busy = self.busy_task.is_some();

        ui.horizontal_wrapped(|ui| {
            subtool_button(
                ui,
                &mut self.security.active_tool,
                SecurityTool::Compress,
                "Comprimir",
            );
            subtool_button(
                ui,
                &mut self.security.active_tool,
                SecurityTool::StampSign,
                "Estampar firma PNG",
            );
            subtool_button(
                ui,
                &mut self.security.active_tool,
                SecurityTool::Watermark,
                "Marca de agua",
            );
            subtool_button(
                ui,
                &mut self.security.active_tool,
                SecurityTool::PageNumbers,
                "Numerar páginas",
            );
            subtool_button(
                ui,
                &mut self.security.active_tool,
                SecurityTool::ProtectUnlock,
                "Proteger / Desbloquear",
            );
            subtool_button(
                ui,
                &mut self.security.active_tool,
                SecurityTool::Redact,
                "Censura real",
            );
        });

        ui.add_space(10.0);

        match self.security.active_tool {
            SecurityTool::Compress => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Comprimir PDF sin perder calidad de texto",
                    "El texto permanece seleccionable; el modo balanceado optimiza solo las imágenes.",
                );
                ui.add_space(6.0);

                if let Some(p) = input_pdf_row(ui, "PDF origen:", &mut self.security.compress_pdf) {
                    self.set_compress_pdf(p);
                }

                ui.horizontal(|ui| {
                    ui.label("Modo:");
                    ui.selectable_value(
                        &mut self.security.compress_mode,
                        CompressMode::Balanced,
                        "Balanceado (optimiza imágenes)",
                    );
                    ui.selectable_value(
                        &mut self.security.compress_mode,
                        CompressMode::Lossless,
                        "Sin pérdida (solo estructura y metadatos)",
                    );
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let is_bal = self.security.compress_mode == CompressMode::Balanced;
                    ui.add_enabled_ui(is_bal, |ui| {
                        ui.label("Máx. px lado mayor:");
                        ui.add(
                            egui::DragValue::new(&mut self.security.compress_max_px)
                                .range(400..=4000)
                                .speed(20),
                        );
                        ui.add_space(12.0);
                        ui.label("Calidad JPEG:");
                        ui.add(egui::Slider::new(&mut self.security.compress_quality, 30..=95));
                    });
                    ui.checkbox(
                        &mut self.security.compress_clean_meta,
                        "Limpiar metadatos",
                    );
                });

                ui.add_space(6.0);
                output_pdf_row(ui, "PDF comprimido:", &mut self.security.compress_output);
                ui.add_space(8.0);

                let pdf_p = PathBuf::from(self.security.compress_pdf.trim());
                let can_run =
                    !busy && pdf_p.is_file() && !self.security.compress_output.trim().is_empty();
                if primary_button(ui, can_run, "Comprimir PDF").clicked() {
                    let req = PdfCompressRequest {
                        pdf: pdf_p,
                        salida: PathBuf::from(self.security.compress_output.trim()),
                        modo: self.security.compress_mode,
                        max_px: self.security.compress_max_px,
                        calidad: self.security.compress_quality,
                        limpiar_meta: self.security.compress_clean_meta,
                    };
                    self.spawn_task(ctx, "Comprimiendo PDF...", move |r| {
                        WorkerEvent::Compress(r.pdf_compress(&req))
                    });
                }

                if let Some(stats) = &self.security.last_compress_stats {
                    ui.add_space(10.0);
                    egui::Frame::default()
                        .fill(BG)
                        .stroke(Stroke::new(1.0_f32, BORDER))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                metric_pill(ui, "Antes", &format_bytes(stats.antes_bytes));
                                metric_pill(ui, "Después", &format_bytes(stats.despues_bytes));
                                badge(
                                    ui,
                                    &format!("Ahorro: {:.1}%", stats.ahorro_pct),
                                    SUCCESS,
                                    SUCCESS_BG,
                                );
                                metric_pill(
                                    ui,
                                    "Imágenes recomprimidas",
                                    &stats.imagenes_recomp.to_string(),
                                );
                            });
                        });
                }
            }),

            SecurityTool::StampSign => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Estampar firma PNG en el PDF",
                    "Coloca tu firma sobre las páginas elegidas con eliminación opcional del fondo blanco.",
                );
                ui.add_space(6.0);

                if let Some(p) = input_pdf_row(ui, "PDF origen:", &mut self.security.sign_pdf) {
                    self.set_sign_pdf(p);
                }

                ui.horizontal(|ui| {
                    ui.label("Imagen de firma:");
                    ui.add_sized(
                        [480.0, 26.0],
                        egui::TextEdit::singleline(&mut self.security.sign_image)
                            .hint_text("Selecciona o arrastra un archivo PNG/JPG de firma..."),
                    );
                    if ui.button("Elegir firma...").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Imagen", &["png", "jpg", "jpeg"])
                            .pick_file()
                        {
                            self.security.sign_image = p.display().to_string();
                        }
                    }
                });

                ui.add_space(6.0);
                ui.columns(2, |cols| {
                    cols[0].vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label("Páginas:");
                            ui.add_sized(
                                [140.0, 26.0],
                                egui::TextEdit::singleline(&mut self.security.sign_pages)
                                    .hint_text("1 o 1,3 o all"),
                            );
                        });
                        ui.add(
                            egui::Slider::new(&mut self.security.sign_pos_x, 0.0..=0.95)
                                .text("Posición X (izq -> der)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.security.sign_pos_y, 0.0..=0.95)
                                .text("Posición Y (arriba -> abajo)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.security.sign_width_pct, 0.05..=0.70)
                                .text("Ancho (% página)"),
                        );
                        ui.checkbox(
                            &mut self.security.sign_remove_bg,
                            "Quitar fondo blanco",
                        );
                        ui.add_enabled_ui(self.security.sign_remove_bg, |ui| {
                            ui.add(
                                egui::Slider::new(&mut self.security.sign_threshold, 120..=250)
                                    .text("Umbral blancura"),
                            );
                        });
                    });

                    // Vista previa esquemática de ubicación de la firma sobre una hoja A4
                    cols[1].vertical_centered(|ui| {
                        ui.label(RichText::new("Vista previa de posición").size(12.0).color(MUTED));
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(120.0, 165.0), egui::Sense::hover());
                        let painter = ui.painter();
                        painter.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(235, 240, 245));
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(4),
                            Stroke::new(1.0_f32, BORDER),
                            egui::StrokeKind::Outside,
                        );
                        let w = rect.width() * self.security.sign_width_pct;
                        let h = (w * 0.42).max(10.0);
                        let x0 = (rect.left() + rect.width() * self.security.sign_pos_x)
                            .clamp(rect.left(), rect.right() - w);
                        let y0 = (rect.top() + rect.height() * self.security.sign_pos_y)
                            .clamp(rect.top(), rect.bottom() - h);
                        let sig_rect = egui::Rect::from_min_size(egui::pos2(x0, y0), vec2(w, h));
                        painter.rect_filled(
                            sig_rect,
                            CornerRadius::same(2),
                            Color32::from_rgba_unmultiplied(23, 120, 110, 160),
                        );
                        painter.rect_stroke(
                            sig_rect,
                            CornerRadius::same(2),
                            Stroke::new(1.5_f32, ACCENT),
                            egui::StrokeKind::Inside,
                        );
                    });
                });

                ui.add_space(6.0);
                output_pdf_row(ui, "PDF firmado:", &mut self.security.sign_output);
                ui.add_space(8.0);

                let pdf_p = PathBuf::from(self.security.sign_pdf.trim());
                let sig_p = PathBuf::from(self.security.sign_image.trim());
                let can_run = !busy
                    && pdf_p.is_file()
                    && sig_p.is_file()
                    && !self.security.sign_pages.trim().is_empty()
                    && !self.security.sign_output.trim().is_empty();
                if primary_button(ui, can_run, "Estampar firma").clicked() {
                    let req = PdfStampSignRequest {
                        pdf: pdf_p,
                        firma: sig_p,
                        paginas: self.security.sign_pages.trim().to_string(),
                        pos_x: self.security.sign_pos_x,
                        pos_y: self.security.sign_pos_y,
                        ancho_pct: self.security.sign_width_pct,
                        quitar_fondo: self.security.sign_remove_bg,
                        umbral: self.security.sign_threshold,
                        salida: PathBuf::from(self.security.sign_output.trim()),
                    };
                    self.spawn_task(ctx, "Estampando firma en PDF...", move |r| {
                        WorkerEvent::StampSign(r.pdf_stamp_sign(&req))
                    });
                }
            }),

            SecurityTool::Watermark => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Marca de agua vectorial",
                    "Añade texto semitransparente rotado en las páginas indicadas.",
                );
                ui.add_space(6.0);

                if let Some(p) = input_pdf_row(ui, "PDF origen:", &mut self.security.wm_pdf) {
                    self.set_wm_pdf(p);
                }

                ui.horizontal(|ui| {
                    ui.label("Texto:");
                    ui.add_sized(
                        [240.0, 26.0],
                        egui::TextEdit::singleline(&mut self.security.wm_text),
                    );
                    ui.add_space(12.0);
                    ui.label("Páginas:");
                    ui.add_sized(
                        [140.0, 26.0],
                        egui::TextEdit::singleline(&mut self.security.wm_pages)
                            .hint_text("all o 1-3"),
                    );
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label("Tamaño:");
                    ui.add(egui::DragValue::new(&mut self.security.wm_size).range(10.0..=160.0));
                    ui.add_space(12.0);
                    ui.label("Ángulo (°):");
                    ui.add(egui::DragValue::new(&mut self.security.wm_angle).range(-180.0..=180.0));
                    ui.add_space(12.0);
                    ui.label("Opacidad:");
                    ui.add(egui::Slider::new(&mut self.security.wm_opacity, 0.05..=0.90));
                });

                ui.add_space(6.0);
                output_pdf_row(ui, "PDF de salida:", &mut self.security.wm_output);
                ui.add_space(8.0);

                let pdf_p = PathBuf::from(self.security.wm_pdf.trim());
                let can_run = !busy
                    && pdf_p.is_file()
                    && !self.security.wm_text.trim().is_empty()
                    && !self.security.wm_pages.trim().is_empty()
                    && !self.security.wm_output.trim().is_empty();
                if primary_button(ui, can_run, "Aplicar marca de agua").clicked() {
                    let req = PdfWatermarkRequest {
                        pdf: pdf_p,
                        texto: self.security.wm_text.clone(),
                        paginas: self.security.wm_pages.trim().to_string(),
                        tamano: self.security.wm_size,
                        angulo: self.security.wm_angle,
                        opacidad: self.security.wm_opacity,
                        salida: PathBuf::from(self.security.wm_output.trim()),
                    };
                    self.spawn_task(ctx, "Aplicando marca de agua...", move |r| {
                        WorkerEvent::Watermark(r.pdf_watermark(&req))
                    });
                }
            }),

            SecurityTool::PageNumbers => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Numerar páginas del PDF",
                    "Inserta numeración al pie usando {n} para página actual y {total} para el total.",
                );
                ui.add_space(6.0);

                if let Some(p) = input_pdf_row(ui, "PDF origen:", &mut self.security.num_pdf) {
                    self.set_num_pdf(p);
                }

                ui.horizontal_wrapped(|ui| {
                    ui.label("Posición:");
                    for pos in [
                        PageNumberPosition::Izq,
                        PageNumberPosition::Centro,
                        PageNumberPosition::Der,
                    ] {
                        ui.selectable_value(&mut self.security.num_pos, pos, pos.label_es());
                    }
                    ui.add_space(12.0);
                    ui.label("Formato:");
                    ui.add_sized(
                        [160.0, 26.0],
                        egui::TextEdit::singleline(&mut self.security.num_format),
                    );
                });

                ui.horizontal(|ui| {
                    ui.label("Desde página:");
                    ui.add(egui::DragValue::new(&mut self.security.num_from).range(1..=9999));
                    ui.add_space(12.0);
                    ui.label("Tamaño fuente:");
                    ui.add(
                        egui::DragValue::new(&mut self.security.num_size)
                            .range(6.0..=36.0)
                            .speed(0.5),
                    );
                });

                ui.add_space(6.0);
                output_pdf_row(ui, "PDF numerado:", &mut self.security.num_output);
                ui.add_space(8.0);

                let pdf_p = PathBuf::from(self.security.num_pdf.trim());
                let can_run = !busy
                    && pdf_p.is_file()
                    && !self.security.num_format.trim().is_empty()
                    && !self.security.num_output.trim().is_empty();
                if primary_button(ui, can_run, "Numerar páginas").clicked() {
                    let req = PdfPageNumbersRequest {
                        pdf: pdf_p,
                        salida: PathBuf::from(self.security.num_output.trim()),
                        posicion: self.security.num_pos,
                        formato: self.security.num_format.clone(),
                        desde: self.security.num_from,
                        tamano: self.security.num_size,
                    };
                    self.spawn_task(ctx, "Numerando páginas...", move |r| {
                        WorkerEvent::PageNumbers(r.pdf_page_numbers(&req))
                    });
                }
            }),

            SecurityTool::ProtectUnlock => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Proteger (AES-256) o Desbloquear PDF",
                    "Cifra localmente un PDF con contraseña o elimina la protección conociendo su clave.",
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    if ui
                        .selectable_value(
                            &mut self.security.sec_mode,
                            ProtectAction::Protect,
                            "Proteger con AES-256",
                        )
                        .clicked()
                    {
                        let p = PathBuf::from(self.security.sec_pdf.trim());
                        if p.is_file() {
                            self.set_sec_pdf(p);
                        }
                    }
                    if ui
                        .selectable_value(
                            &mut self.security.sec_mode,
                            ProtectAction::Unlock,
                            "Desbloquear PDF",
                        )
                        .clicked()
                    {
                        let p = PathBuf::from(self.security.sec_pdf.trim());
                        if p.is_file() {
                            self.set_sec_pdf(p);
                        }
                    }
                });

                ui.add_space(6.0);
                if let Some(p) = input_pdf_row(ui, "PDF origen:", &mut self.security.sec_pdf) {
                    self.set_sec_pdf(p);
                }

                ui.horizontal(|ui| {
                    ui.label("Contraseña:");
                    ui.add_sized(
                        [240.0, 26.0],
                        egui::TextEdit::singleline(&mut self.security.sec_password)
                            .password(!self.security.sec_show_password),
                    );
                    ui.checkbox(&mut self.security.sec_show_password, "Mostrar");
                });

                if self.security.sec_mode == ProtectAction::Protect {
                    ui.horizontal(|ui| {
                        ui.label("Contraseña de propietario (opcional):");
                        ui.add_sized(
                            [220.0, 26.0],
                            egui::TextEdit::singleline(&mut self.security.sec_owner_password)
                                .password(!self.security.sec_show_password)
                                .hint_text("Vacío = misma contraseña"),
                        );
                    });
                }

                ui.add_space(6.0);
                output_pdf_row(ui, "PDF de salida:", &mut self.security.sec_output);
                ui.add_space(8.0);

                let pdf_p = PathBuf::from(self.security.sec_pdf.trim());
                let can_run = !busy
                    && pdf_p.is_file()
                    && !self.security.sec_password.is_empty()
                    && !self.security.sec_output.trim().is_empty();
                let btn_label = match self.security.sec_mode {
                    ProtectAction::Protect => "Cifrar PDF (AES-256)",
                    ProtectAction::Unlock => "Quitar contraseña",
                };
                if primary_button(ui, can_run, btn_label).clicked() {
                    match self.security.sec_mode {
                        ProtectAction::Protect => {
                            let owner = self.security.sec_owner_password.trim();
                            let req = PdfProtectRequest {
                                pdf: pdf_p,
                                password: self.security.sec_password.clone(),
                                owner_password: (!owner.is_empty()).then(|| owner.to_string()),
                                salida: PathBuf::from(self.security.sec_output.trim()),
                            };
                            self.spawn_task(ctx, "Cifrando PDF con AES-256...", move |r| {
                                WorkerEvent::Protect(r.pdf_protect(&req))
                            });
                        }
                        ProtectAction::Unlock => {
                            let req = PdfUnlockRequest {
                                pdf: pdf_p,
                                password: self.security.sec_password.clone(),
                                salida: PathBuf::from(self.security.sec_output.trim()),
                            };
                            self.spawn_task(ctx, "Desbloqueando PDF...", move |r| {
                                WorkerEvent::Unlock(r.pdf_unlock(&req))
                            });
                        }
                    }
                }
            }),

            SecurityTool::Redact => card_frame(ui, |ui| {
                section_heading(
                    ui,
                    "Censura real de texto",
                    "Elimina definitivamente el texto coincidente del documento (no coloca un simple recuadro encima).",
                );
                ui.add_space(6.0);

                if let Some(p) = input_pdf_row(ui, "PDF origen:", &mut self.security.redact_pdf) {
                    self.set_redact_pdf(p);
                }

                ui.horizontal(|ui| {
                    ui.label("Texto a censurar:");
                    let edit = ui.add_sized(
                        [280.0, 26.0],
                        egui::TextEdit::singleline(&mut self.security.redact_term_input)
                            .hint_text("Nombre, DNI, teléfono, correo..."),
                    );
                    let enter_pressed =
                        edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.button("+ Añadir término").clicked() || enter_pressed)
                        && !self.security.redact_term_input.trim().is_empty()
                    {
                        let term = self.security.redact_term_input.trim().to_string();
                        if !self.security.redact_terms.contains(&term) {
                            self.security.redact_terms.push(term);
                        }
                        self.security.redact_term_input.clear();
                    }
                });

                ui.add_space(6.0);
                if self.security.redact_terms.is_empty() {
                    ui.label(
                        RichText::new("Añade uno o varios términos para eliminarlos definitivamente del PDF.")
                            .color(MUTED),
                    );
                } else {
                    let mut remove_idx: Option<usize> = None;
                    ui.horizontal_wrapped(|ui| {
                        for (idx, term) in self.security.redact_terms.iter().enumerate() {
                            egui::Frame::default()
                                .fill(DANGER_BG)
                                .stroke(Stroke::new(1.0_f32, DANGER))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(term).color(TEXT).size(12.0));
                                        if ui.small_button("x").clicked() {
                                            remove_idx = Some(idx);
                                        }
                                    });
                                });
                        }
                    });
                    if let Some(idx) = remove_idx {
                        self.security.redact_terms.remove(idx);
                    }
                }

                ui.add_space(6.0);
                ui.checkbox(
                    &mut self.security.redact_clean_meta,
                    "Borrar también metadatos del PDF",
                );
                output_pdf_row(ui, "PDF censurado:", &mut self.security.redact_output);
                ui.add_space(8.0);

                let pdf_p = PathBuf::from(self.security.redact_pdf.trim());
                let mut effective_terms = self.security.redact_terms.clone();
                let draft = self.security.redact_term_input.trim();
                if !draft.is_empty() && !effective_terms.iter().any(|t| t == draft) {
                    effective_terms.push(draft.to_string());
                }

                let can_run = !busy
                    && pdf_p.is_file()
                    && !effective_terms.is_empty()
                    && !self.security.redact_output.trim().is_empty();
                if primary_button(ui, can_run, "Aplicar censura real").clicked() {
                    let req = PdfRedactRequest {
                        pdf: pdf_p,
                        buscar: effective_terms,
                        limpiar_meta: self.security.redact_clean_meta,
                        salida: PathBuf::from(self.security.redact_output.trim()),
                    };
                    self.spawn_task(ctx, "Aplicando censura real al PDF...", move |r| {
                        WorkerEvent::Redact(r.pdf_redact(&req))
                    });
                }
            }),
        }
    }

    fn draw_settings_modal(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new("Ajustes del entorno local")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(640.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Deja vacío un campo para usar la detección automática portable.")
                        .color(MUTED),
                );
                ui.add_space(8.0);

                ui.label("Ruta manual a Python:");
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [490.0, 26.0],
                        egui::TextEdit::singleline(&mut self.settings_python_draft)
                            .hint_text("Detección automática"),
                    );
                    if ui.button("Buscar...").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Ejecutable Python", &["exe"])
                            .pick_file()
                        {
                            self.settings_python_draft = p.display().to_string();
                        }
                    }
                });
                if let Some(cur) = &self.env.python_path {
                    ui.label(
                        RichText::new(format!(
                            "Activo: {} ({})",
                            cur.display(),
                            self.env.python_source.label_es()
                        ))
                        .size(11.5)
                        .color(MUTED),
                    );
                }

                ui.add_space(8.0);
                ui.label("Ruta manual al motor de conversión:");
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [490.0, 26.0],
                        egui::TextEdit::singleline(&mut self.settings_engine_draft)
                            .hint_text("Detección automática"),
                    );
                    if ui.button("Buscar...").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Script Python", &["py"])
                            .pick_file()
                        {
                            self.settings_engine_draft = p.display().to_string();
                        }
                    }
                });
                if let Some(cur) = &self.env.engine_path {
                    ui.label(
                        RichText::new(format!(
                            "Activo: {} ({})",
                            cur.display(),
                            self.env.engine_source.label_es()
                        ))
                        .size(11.5)
                        .color(MUTED),
                    );
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("Archivo de configuración: {}", self.env.config_file.display()))
                        .size(11.5)
                        .color(MUTED),
                );

                if let Some(msg) = &self.settings_feedback {
                    ui.add_space(4.0);
                    ui.label(RichText::new(msg).color(WARNING));
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, true, "Guardar y re-verificar").clicked() {
                        let py_trim = self.settings_python_draft.trim();
                        let eng_trim = self.settings_engine_draft.trim();
                        self.config.python_path =
                            (!py_trim.is_empty()).then(|| PathBuf::from(py_trim));
                        self.config.engine_path =
                            (!eng_trim.is_empty()).then(|| PathBuf::from(eng_trim));
                        match save_config(&self.config) {
                            Ok(_) => {
                                self.show_settings = false;
                                self.trigger_health_check(ctx);
                            }
                            Err(e) => {
                                self.settings_feedback = Some(e);
                            }
                        }
                    }
                    if ui.button("Restaurar automático").clicked() {
                        self.settings_python_draft.clear();
                        self.settings_engine_draft.clear();
                        self.config = UserConfig::default();
                        match save_config(&self.config) {
                            Ok(_) => {
                                self.settings_feedback =
                                    Some("Rutas restablecidas a detección automática.".to_string());
                                self.trigger_health_check(ctx);
                            }
                            Err(e) => {
                                self.settings_feedback = Some(e);
                            }
                        }
                    }
                    if ui.button("Cerrar").clicked() {
                        self.show_settings = false;
                    }
                });
            });

        if !open {
            self.show_settings = false;
        }
    }
}

fn apply_theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.faint_bg_color = PANEL;
    visuals.extreme_bg_color = BG;
    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke.color = TEXT;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke.color = TEXT;
    visuals.widgets.hovered.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.hovered.bg_fill = ACCENT_SOFT;
    visuals.widgets.hovered.fg_stroke.color = ACCENT;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.active.fg_stroke.color = ACCENT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.text_cursor.blink = false;
    ctx.set_visuals(visuals);

    ctx.style_mut(|s| {
        s.spacing.interact_size.y = 26.0;
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.animation_time = 0.08;
    });
}

fn badge(ui: &mut Ui, label: &str, fg: Color32, bg: Color32) -> egui::Response {
    egui::Frame::default()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.35)))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.add(egui::Label::new(
                RichText::new(label).size(11.5).color(fg).strong(),
            ))
        })
        .response
}

fn metric_pill(ui: &mut Ui, title: &str, value: &str) {
    egui::Frame::default()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{title}:")).size(11.5).color(MUTED));
                ui.label(RichText::new(value).size(12.0).strong().color(TEXT));
            });
        });
}

fn card_frame(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let target_w = (ui.available_width() - 8.0).max(240.0);
    egui::Frame::default()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_min_width(target_w);
            add_contents(ui);
        });
}

fn office_motor_ui_label(mode: OfficeEngineMode) -> &'static str {
    match mode {
        OfficeEngineMode::Auto => "Automático (Office o LibreOffice)",
        OfficeEngineMode::Office => "Microsoft Office",
        OfficeEngineMode::LibreOffice => "LibreOffice",
    }
}

fn section_heading(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(14.5).strong().color(TEXT));
    ui.label(RichText::new(subtitle).size(12.0).color(MUTED));
}

fn tab_button<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, target: T, label: &str) {
    let selected = *current == target;
    let text = if selected {
        RichText::new(label).strong().color(ACCENT)
    } else {
        RichText::new(label).color(TEXT)
    };
    let btn = egui::Button::new(text)
        .fill(if selected { ACCENT_SOFT } else { PANEL })
        .stroke(Stroke::new(1.0_f32, if selected { ACCENT } else { BORDER }))
        .min_size(vec2(140.0, 30.0));
    if ui.add(btn).clicked() {
        *current = target;
    }
}

fn subtool_button<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, target: T, label: &str) {
    let selected = *current == target;
    let text = if selected {
        RichText::new(label).strong().color(ACCENT)
    } else {
        RichText::new(label).color(TEXT)
    };
    let btn = egui::Button::new(text)
        .fill(if selected { ACCENT_SOFT } else { CARD })
        .stroke(Stroke::new(1.0_f32, if selected { ACCENT } else { BORDER }));
    if ui.add(btn).clicked() {
        *current = target;
    }
}

fn primary_button(ui: &mut Ui, enabled: bool, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).strong().color(if enabled {
        BG
    } else {
        MUTED
    }))
    .fill(if enabled { ACCENT } else { PANEL })
    .stroke(Stroke::new(1.0_f32, if enabled { ACCENT } else { BORDER }))
    .min_size(vec2(150.0, 30.0));
    ui.add_enabled(enabled, btn)
}

fn input_pdf_row(ui: &mut Ui, label: &str, value: &mut String) -> Option<PathBuf> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.label(label);
        let resp = ui.add_sized(
            [440.0, 26.0],
            egui::TextEdit::singleline(value).hint_text("Selecciona o arrastra un PDF..."),
        );
        if resp.changed() {
            let p = PathBuf::from(value.trim());
            if is_pdf_file(&p) && p.is_file() {
                picked = Some(p);
            }
        }
        if ui.button("Elegir PDF...").clicked() {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .pick_file()
            {
                picked = Some(p);
            }
        }
    });
    picked
}

fn output_pdf_row(ui: &mut Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add_sized(
            [440.0, 26.0],
            egui::TextEdit::singleline(value).hint_text("Ruta del PDF de salida..."),
        );
        if ui.button("Guardar como...").clicked() {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .save_file()
            {
                *value = p.display().to_string();
            }
        }
    });
}

fn output_folder_row(ui: &mut Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add_sized(
            [440.0, 26.0],
            egui::TextEdit::singleline(value).hint_text("Carpeta de salida..."),
        );
        if ui.button("Elegir carpeta...").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                *value = dir.display().to_string();
            }
        }
    });
}

fn file_list_box(
    ui: &mut Ui,
    id: &str,
    files: &[PathBuf],
    selected: &mut Option<usize>,
    empty_hint: &str,
) {
    egui::Frame::default()
        .fill(BG)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt(id)
                .max_height(130.0)
                .show(ui, |ui| {
                    if files.is_empty() {
                        ui.label(RichText::new(empty_hint).color(MUTED));
                        return;
                    }
                    for (idx, path) in files.iter().enumerate() {
                        let is_sel = *selected == Some(idx);
                        let label = format!("{}. {}", idx + 1, path.display());
                        if ui.selectable_label(is_sel, label).clicked() {
                            *selected = Some(idx);
                        }
                    }
                });
        });
}

fn is_pdf_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

fn is_office_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "docx" | "doc" | "rtf" | "odt" | "pptx" | "ppt" | "odp" | "xlsx" | "xls" | "ods"
            )
        })
}

fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff"
            )
        })
}

fn suggested_sibling_pdf(base: &Path, suffix: &str) -> PathBuf {
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("documento");
    base.with_file_name(format!("{stem}{suffix}.pdf"))
}

fn suggested_sibling_dir(base: &Path, suffix: &str) -> PathBuf {
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("documento");
    base.with_file_name(format!("{stem}{suffix}"))
}

fn resolve_convert_output(input: &Path, output_raw: &str, suffix_ext: &str) -> Option<PathBuf> {
    if output_raw.is_empty() {
        return None;
    }
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("documento");
    let default_name = format!("{stem}{suffix_ext}");
    resolve_convert_output_exact(output_raw, &default_name)
}

fn resolve_convert_output_exact(output_raw: &str, default_filename: &str) -> Option<PathBuf> {
    if output_raw.is_empty() {
        return None;
    }
    let out = PathBuf::from(output_raw);
    if out.is_dir() || output_raw.ends_with('\\') || output_raw.ends_with('/') {
        Some(out.join(default_filename))
    } else {
        Some(out)
    }
}

fn combine_report_and_logs(report: &str, stderr_log: &str) -> String {
    let rep = report.trim();
    let log = stderr_log.trim();
    match (rep.is_empty(), log.is_empty()) {
        (true, true) => String::new(),
        (false, true) => rep.to_string(),
        (true, false) => log.to_string(),
        (false, false) => format!("{rep}\n\n=== Registro del proceso ===\n{log}"),
    }
}

fn format_engine_error(err: &EngineError) -> String {
    if err.stderr_log.trim().is_empty() {
        err.message.clone()
    } else {
        format!("{}\n\n=== Detalle stderr ===\n{}", err.message, err.stderr_log)
    }
}

fn file_name_or_full(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(ToString::to_string)
        .unwrap_or_else(|| path.display().to_string())
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_selects_recommended_format_unless_overridden_for_same_file() {
        let file_a = PathBuf::from(r"E:\docs\presentacion.pdf");
        let file_b = PathBuf::from(r"E:\docs\informe.pdf");

        let mut state = ConvertState::default();
        let inspect_pptx = PdfInspectResult {
            ok: true,
            cifrado: false,
            recomendado: "pptx".to_string(),
            ..Default::default()
        };
        let inspect_docx = PdfInspectResult {
            ok: true,
            cifrado: false,
            recomendado: "docx".to_string(),
            ..Default::default()
        };

        state.apply_inspect_recommendation(&file_a, &inspect_pptx);
        assert!(state.pdf_target == PdfConvertTarget::Pptx);

        // El usuario cambia manualmente a XLSX para file_a.
        state.pdf_target = PdfConvertTarget::Xlsx;
        state.pdf_target_manual_for = Some(file_a.clone());

        // Una nueva inspección de file_a no sobreescribe la elección manual.
        state.apply_inspect_recommendation(&file_a, &inspect_pptx);
        assert!(state.pdf_target == PdfConvertTarget::Xlsx);

        // Para otro archivo file_b sí aplica la recomendación.
        state.apply_inspect_recommendation(&file_b, &inspect_docx);
        assert!(state.pdf_target == PdfConvertTarget::Docx);
    }
}
