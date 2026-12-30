//! DocBridge — Interfaz portátil de escritorio en Windows para conversión y utilidades PDF 100% locales.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use docbridge_core::{
    detect_environment, load_config, open_containing_folder, open_file, save_config, Batch,
    Capabilities, DetectedEnvironment, EngineRunner, FileInfo, Job, PdfInspectResult, Status,
    UserConfig,
};
use eframe::egui::{self, vec2, Color32, CornerRadius, Margin, RichText, Stroke, Ui};
use rfd::FileDialog;
mod options;
mod workspace;
use options::{Options, PDF_TOOLS};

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
        .with_title("DocBridge — Documentos locales")
        .with_inner_size([1160.0, 810.0])
        .with_min_inner_size([940.0, 620.0])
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

fn card_frame(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let target_w = (ui.available_width() - 28.0).max(240.0);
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Tab {
    #[default]
    Convert,
    Pdf,
    Data,
    Images,
    History,
    Diagnostics,
}
const TABS: [(Tab, &str, &str); 6] = [
    (
        Tab::Convert,
        "Convertir",
        "Elige los documentos y un formato de salida común.",
    ),
    (
        Tab::Pdf,
        "Herramientas PDF",
        "Organiza páginas, optimiza archivos y protege tus documentos.",
    ),
    (
        Tab::Data,
        "Datos y tablas",
        "Exporta hojas completas o convierte archivos tabulares.",
    ),
    (
        Tab::Images,
        "Imágenes",
        "Combina imágenes en un PDF o convierte cada archivo por separado.",
    ),
    (
        Tab::History,
        "Cola e historial",
        "Resultados de esta sesión. Los documentos se procesan de uno en uno.",
    ),
    (
        Tab::Diagnostics,
        "Motor y diagnóstico",
        "Comprueba los componentes instalados y las rutas de este equipo.",
    ),
];

enum Event {
    Detection(DetectedEnvironment, Result<Capabilities, String>),
    Inspected(Tab, Result<Vec<FileInfo>, String>),
    Audit(Result<PdfInspectResult, String>),
    Report(Result<String, String>),
}

#[derive(Default)]
struct Selection {
    files: Vec<FileInfo>,
    target: String,
    name: String,
    opts: Options,
}

impl Selection {
    fn recommend(&mut self) {
        if self.target.is_empty() {
            if let Some(first) = self.files.first() {
                self.target = first.recommended.clone();
            }
        }
    }
}

struct DocBridgeApp {
    tab: Tab,
    selections: [Selection; 4],
    config: UserConfig,
    env: Option<DetectedEnvironment>,
    caps: Capabilities,
    runner: Option<EngineRunner>,
    python: String,
    engine: String,
    detecting: bool,
    pending_input: usize,
    incoming: std::collections::VecDeque<(Tab, Vec<PathBuf>)>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    batch: Batch,
    selected: usize,
    error: String,
    report: String,
    auditing: bool,
}

fn path_text(p: Option<&Path>) -> String {
    p.map(|p| p.display().to_string()).unwrap_or_default()
}

fn path_value(text: &str) -> Option<PathBuf> {
    (!text.trim().is_empty()).then(|| PathBuf::from(text.trim()))
}

impl DocBridgeApp {
    fn new(ctx: &egui::Context) -> Self {
        apply_theme(ctx);
        let mut app = Self::with_config(load_config());
        app.detect(ctx);
        app
    }

    fn with_config(config: UserConfig) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tab: Tab::Convert,
            selections: Default::default(),
            python: path_text(config.python_path.as_deref()),
            engine: path_text(config.engine_path.as_deref()),
            config,
            env: None,
            caps: Default::default(),
            runner: None,
            detecting: false,
            pending_input: 0,
            incoming: Default::default(),
            tx,
            rx,
            batch: Batch::default(),
            selected: 0,
            error: String::new(),
            report: String::new(),
            auditing: false,
        }
    }

    fn background(&self, ctx: &egui::Context, task: impl FnOnce() -> Event + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(task());
            ctx.request_repaint();
        });
    }

    fn save(&mut self) {
        if let Err(msg) = save_config(&self.config) {
            self.error = msg;
        }
    }

    fn detect(&mut self, ctx: &egui::Context) {
        if self.detecting {
            return;
        }
        self.error.clear();
        self.detecting = true;
        let cfg = self.config.clone();
        self.background(ctx, move || {
            let env = detect_environment(&cfg);
            let result = match (&env.python_path, &env.engine_path) {
                (Some(p), Some(e)) => EngineRunner::new(p.clone(), e.clone())
                    .capabilities()
                    .map(|o| o.data)
                    .map_err(|e| e.to_string()),
                _ => Err(
                    "Indica la ubicación de Python y docbridge_engine.py en Motor y diagnóstico."
                        .into(),
                ),
            };
            Event::Detection(env, result)
        });
    }

    fn add(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if matches!(self.tab, Tab::History | Tab::Diagnostics) {
            self.tab = Tab::Convert;
        }
        self.incoming.push_back((self.tab, paths));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Detection(env, result) => {
                    self.detecting = false;
                    self.runner = None;
                    self.caps = Default::default();
                    match result {
                        Ok(caps) => {
                            self.runner = Some(EngineRunner::new(
                                env.python_path.clone().unwrap(),
                                env.engine_path.clone().unwrap(),
                            ));
                            self.caps = caps;
                        }
                        Err(e) => self.error = e,
                    }
                    self.env = Some(env);
                }
                Event::Inspected(tab, result) => {
                    self.pending_input = 0;
                    match result {
                        Err(e) => self.error = e,
                        Ok(mut files) => {
                            let selection = &mut self.selections[tab as usize];
                            if tab == Tab::Pdf && selection.opts.tool == "stamp-sign" {
                                if let Some(signature) = files.iter().find(|f| f.format == "png") {
                                    selection.opts.extra = signature.path.display().to_string();
                                    files.retain(|f| f.format != "png");
                                }
                            }
                            if tab == Tab::Pdf && selection.opts.tool == "replace" {
                                let base = usize::from(selection.files.is_empty());
                                if let Some(index) = files
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, f)| f.format == "pdf")
                                    .nth(base)
                                    .map(|(i, _)| i)
                                {
                                    selection.opts.extra =
                                        files.remove(index).path.display().to_string();
                                }
                            }
                            let prev = files.len();
                            files.retain(|f| match tab {
                                Tab::Pdf => f.format == "pdf",
                                Tab::Images => matches!(
                                    f.format.as_str(),
                                    "png" | "jpg" | "webp" | "tiff" | "bmp"
                                ),
                                Tab::Data => matches!(
                                    f.format.as_str(),
                                    "xlsx" | "ods" | "tsv" | "csv" | "json"
                                ),
                                _ => true,
                            });
                            if files.len() != prev {
                                self.error = format!(
                                    "Se omitieron {} archivos incompatibles con esta sección.",
                                    prev - files.len()
                                );
                            }
                            selection.files.append(&mut files);
                            selection.recommend();
                        }
                    }
                }
                Event::Audit(r) => {
                    self.auditing = false;
                    match r {
                        Ok(pdf)=> self.report=format!("{}\n\n{} páginas · {} horizontales · {} escaneadas\n{} caracteres · {} imágenes · {} tablas en la muestra\nFormato recomendado  {}\n\n{}",
                            pdf.archivo, pdf.paginas, pdf.horizontales,pdf.escaneadas,pdf.caracteres,pdf.imagenes,pdf.tablas_muestra,
                            pdf.recomendado.to_uppercase(),pdf.metadatos.into_iter().filter_map(|(k,v)|v.map(|s|format!("{k}   {s}"))).collect::<Vec<_>>().join("\n")),
                        Err(e)=> self.error=e,
                    }
                }
                Event::Report(r) => match r {
                    Ok(text) => self.report = text,
                    Err(e) => self.error = e,
                },
            }
        }
        if self.pending_input == 0 && !self.detecting && self.runner.is_some() {
            if let (Some(runner), Some((tab, paths))) =
                (self.runner.clone(), self.incoming.pop_front())
            {
                self.pending_input = paths.len();
                self.background(ctx, move || {
                    let files = docbridge_core::collect_files(paths)
                        .and_then(|paths| runner.inspect(&paths).map_err(|e| e.to_string()));
                    Event::Inspected(tab, files)
                });
            }
        }
        let repaint = ctx.clone();
        self.batch
            .poll(self.runner.as_ref(), move || repaint.request_repaint());
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("navigation")
            .exact_width(211.)
            .resizable(false)
            .frame(
                egui::Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(14, 20)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("D").strong().size(22.).color(ACCENT));
                    ui.label(RichText::new("DocBridge").strong().size(21.));
                });
                ui.add_space(5.);
                ui.label(RichText::new("DOCUMENTOS LOCALES").size(10.5).color(MUTED));
                ui.add_space(24.);
                for (i, (tab, title, _)) in TABS.iter().enumerate() {
                    if i == 4 {
                        ui.add_space(15.);
                        ui.separator();
                        ui.add_space(12.);
                    }
                    let selected = self.tab == *tab;
                    let text = if *tab == Tab::Images {
                        "Imágenes a PDF / Lote"
                    } else {
                        title
                    };
                    let btn = egui::Button::new(RichText::new(text).size(14.).color(if selected {
                        ACCENT
                    } else {
                        TEXT
                    }))
                    .fill(if selected { ACCENT_SOFT } else { PANEL })
                    .stroke(Stroke::NONE)
                    .min_size(vec2(ui.available_width(), 38.));
                    if ui.add(btn).clicked() {
                        self.tab = *tab;
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        RichText::new("Sin conexión  ·  Sin telemetría")
                            .size(11.)
                            .color(MUTED),
                    );
                    if self.detecting {
                        badge(ui, "Detectando motor…", WARNING, WARNING_BG);
                    } else if self.runner.is_some() {
                        badge(
                            ui,
                            &format!("Python {}  ·  Listo", self.caps.python_version),
                            SUCCESS,
                            SUCCESS_BG,
                        );
                    } else {
                        badge(ui, "Revisar motor", DANGER, DANGER_BG);
                    }
                });
            });
    }
}

impl eframe::App for DocBridgeApp {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.draw(ctx);
    }
}

impl DocBridgeApp {
    fn draw(&mut self, ctx: &egui::Context) {
        self.add(ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|d| d.path.clone())
                .collect()
        }));
        self.poll(ctx);
        self.sidebar(ctx);
        let mut cancel = false;
        if let Some(row) = self
            .batch
            .entries()
            .iter()
            .find(|r| r.status == Status::Running)
        {
            egui::TopBottomPanel::bottom("status")
                .frame(egui::Frame::default().fill(PANEL).inner_margin(12))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let label = if row.message.is_empty() {
                            "Iniciando…"
                        } else {
                            &row.message
                        };
                        ui.label(RichText::new(file_name_or_full(&row.job.inputs[0])).strong());
                        ui.label(label);
                    });
                    let percent = row.percent;
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::ProgressBar::new(percent as f32 / 100.)
                                .desired_width(ui.available_width() - 190.)
                                .show_percentage(),
                        );
                        if ui.button("Cancelar").clicked() {
                            cancel = true;
                        }
                        if ui.button("Ver cola").clicked() {
                            self.tab = Tab::History;
                        }
                    });
                });
        }
        if cancel {
            self.batch.cancel(false);
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(24, 19)),
            )
            .show(ctx, |ui| {
                let (_, title, subtitle) = TABS[self.tab as usize];
                ui.label(RichText::new(title).size(25.).strong());
                ui.colored_label(MUTED, subtitle);
                if !self.error.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("Cerrar").clicked() {
                            self.error.clear();
                        }
                        ui.colored_label(DANGER, &self.error);
                    });
                }
                ui.add_space(12.);
                egui::ScrollArea::vertical()
                    .id_salt(self.tab as usize)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::History => self.history(ui),
                        Tab::Diagnostics => self.diagnostics(ui),
                        _ => self.workspace(ui),
                    });
            });
        if !self.report.is_empty() {
            let mut open = true;
            egui::Window::new("Inspección e informe")
                .open(&mut open)
                .default_width(650.)
                .vscroll(true)
                .show(ctx, |ui| {
                    ui.label(&self.report);
                });
            if !open {
                self.report.clear();
            }
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            egui::Area::new("drop".into())
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
                .show(ctx, |ui| {
                    egui::Frame::default()
                        .inner_margin(28)
                        .fill(ACCENT_SOFT)
                        .stroke(Stroke::new(2_f32, ACCENT))
                        .show(ui, |ui| ui.heading("Suelta aquí tus documentos"));
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn render_all_sections_and_enqueue_in_order() {
        let ctx = egui::Context::default();
        apply_theme(&ctx);
        let mut app = DocBridgeApp::with_config(UserConfig::default());
        app.runner = Some(EngineRunner::new("python.exe".into(), "engine.py".into()));
        app.caps.pdf_tools = PDF_TOOLS.iter().map(|(name, _)| (*name).into()).collect();
        for (tab, source, target) in [
            (Tab::Convert, "docx", "pdf"),
            (Tab::Pdf, "pdf", "txt"),
            (Tab::Data, "xlsx", "csv"),
            (Tab::Images, "jpg", "pdf"),
        ] {
            app.caps
                .conversions
                .insert(source.into(), vec![target.into()]);
            for n in [2, 1] {
                app.selections[tab as usize].files.push(FileInfo {
                    path: format!("entrada_{n}.{source}").into(),
                    format: source.into(),
                    range: n.to_string(),
                    pages: (tab == Tab::Pdf).then_some(2),
                    ..Default::default()
                });
            }
        }
        for (tab, _, _) in TABS {
            app.tab = tab;
            for &(tool, _) in
                PDF_TOOLS
                    .iter()
                    .take(if tab == Tab::Pdf { PDF_TOOLS.len() } else { 1 })
            {
                app.selections[Tab::Pdf as usize].opts.tool = tool.into();
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(940., 620.),
                    )),
                    ..Default::default()
                };
                let frame = ctx.run(input, |ctx| app.draw(ctx));
                assert!(!frame.shapes.is_empty());
            }
        }
        app.tab = Tab::Pdf;
        app.enqueue("merge", true).unwrap();
        let row = &app.batch.entries()[0];
        assert_eq!(row.job.inputs[0], Path::new("entrada_2.pdf"));
        assert_eq!(row.job.options["ranges"], serde_json::json!(["2", "1"]));
        app.tab = Tab::Images;
        app.enqueue("convert", false).unwrap();
        assert_eq!(app.batch.entries().len(), 3);
    }

    #[test]
    fn auto_selects_recommended_format_unless_overridden_for_same_file() {
        let mut selection = Selection::default();
        selection.files.push(FileInfo {
            recommended: "pptx".into(),
            ..Default::default()
        });
        selection.recommend();
        assert_eq!(selection.target, "pptx");
        selection.target = "xlsx".into();
        selection.recommend();
        assert_eq!(selection.target, "xlsx");
    }
}
