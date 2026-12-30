use super::*;
use docbridge_core::{pages, Entry};
use options::format_name;

fn primary(ui: &mut Ui, enabled: bool, label: &str) -> bool {
    let button =
        egui::Button::new(
            RichText::new(label)
                .strong()
                .color(if enabled { BG } else { MUTED }),
        )
        .fill(if enabled { ACCENT } else { PANEL })
        .min_size(vec2(144., 34.));
    ui.add_enabled(enabled, button).clicked()
}

fn list_files(ui: &mut Ui, selection: &mut Selection, merge: bool) {
    let count = selection.files.len();
    if count == 0 {
        return;
    }
    let mut remove = None;
    let mut swap = None;
    egui::ScrollArea::vertical()
        .id_salt("files")
        .max_height(182.)
        .show_rows(ui, 30., count, |ui, range| {
            for i in range {
                let f = &mut selection.files[i];
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [26., 22.],
                            egui::Label::new(RichText::new(format!("{:02}", i + 1)).color(MUTED)),
                        );
                        badge(ui, &f.format.to_uppercase(), ACCENT, ACCENT_SOFT);
                        let mut stats = format_bytes(f.bytes);
                        if let Some(n) = f.pages {
                            stats.push_str(&format!("  ·  {n} pág."));
                        }
                        if !f.sheets.is_empty() {
                            stats.push_str(&format!("  ·  {} hojas", f.sheets.len()));
                        }
                        if f.encrypted {
                            stats.push_str("  ·  Protegido");
                        }
                        let name = file_name_or_full(&f.path);
                        let width =
                            (ui.available_width() - if merge { 415. } else { 315. }).max(70.);
                        ui.add_sized([width, 24.], egui::Label::new(name).truncate())
                            .on_hover_text(f.path.display().to_string());
                        if f.error.is_empty() {
                            ui.add_sized(
                                [155., 24.],
                                egui::Label::new(RichText::new(stats).color(MUTED)).truncate(),
                            );
                        } else {
                            ui.colored_label(WARNING, "Revisar archivo")
                                .on_hover_text(&f.error);
                        }
                        if merge {
                            ui.add(
                                egui::TextEdit::singleline(&mut f.range)
                                    .desired_width(94.)
                                    .hint_text("Todas"),
                            );
                        }
                        if ui
                            .add_enabled(i > 0, egui::Button::new("↑"))
                            .on_hover_text("Subir")
                            .clicked()
                        {
                            swap = Some((i, i - 1));
                        }
                        if ui
                            .add_enabled(i + 1 < count, egui::Button::new("↓"))
                            .on_hover_text("Bajar")
                            .clicked()
                        {
                            swap = Some((i, i + 1));
                        }
                        if ui.small_button("Quitar").clicked() {
                            remove = Some(i);
                        }
                    })
                });
            }
        });
    if let Some(i) = remove {
        selection.files.remove(i);
    }
    if let Some((i, j)) = swap {
        selection.files.swap(i, j);
    }
    if selection.files.is_empty() {
        *selection = Selection::default();
    }
}

impl DocBridgeApp {
    pub(super) fn workspace(&mut self, ui: &mut Ui) {
        let tab = self.tab;
        let i = tab as usize;
        if tab == Tab::Pdf {
            let tool = &mut self.selections[i].opts.tool;
            ui.horizontal_wrapped(|ui| {
                for &(key, label) in PDF_TOOLS {
                    let available = self.caps.pdf_tools.iter().any(|s| s == key);
                    ui.add_enabled_ui(available, |ui| {
                        ui.selectable_value(tool, key.into(), label);
                    });
                }
            });
            ui.add_space(8.);
        }
        let count = self.selections[i].files.len();
        let merge = tab == Tab::Pdf && self.selections[i].opts.tool == "merge";
        let mut audit = None;
        card_frame(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("Archivos  ·  {count}"))
                        .strong()
                        .size(16.),
                );
                if ui.button("Añadir archivos…").clicked() {
                    if let Some(paths) = FileDialog::new().pick_files() {
                        self.add(paths);
                    }
                }
                if ui.button("Añadir carpeta…").clicked() {
                    if let Some(path) = FileDialog::new().pick_folder() {
                        self.add(vec![path]);
                    }
                }
                if count > 0 && ui.button("Vaciar").clicked() {
                    let tool = self.selections[i].opts.tool.clone();
                    self.selections[i] = Selection::default();
                    self.selections[i].opts.tool = tool;
                }
                let files = &self.selections[i].files;
                if files.len() == 1
                    && files[0].format == "pdf"
                    && !files[0].encrypted
                    && ui
                        .add_enabled(!self.auditing, egui::Button::new("Inspección detallada"))
                        .clicked()
                {
                    audit = Some(files[0].path.clone());
                }
            });
            ui.add_space(6.);
            if self.pending_input > 0 || !self.incoming.is_empty() {
                ui.colored_label(ACCENT, "Leyendo archivos y metadatos…");
            }
            if self.selections[i].files.is_empty() {
                egui::Frame::default()
                    .fill(PANEL)
                    .stroke(Stroke::new(1_f32, BORDER))
                    .corner_radius(6)
                    .inner_margin(18)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.add_space(20.);
                            ui.label(
                                RichText::new("Arrastra archivos o carpetas aquí")
                                    .strong()
                                    .size(17.),
                            );
                            ui.colored_label(
                                MUTED,
                                match tab {
                                    Tab::Images => "PNG, JPG, WebP, BMP y TIFF",
                                    Tab::Pdf => "PDF · Puedes cambiar el orden antes de unirlos",
                                    Tab::Data => "XLSX, ODS, CSV, TSV y JSON",
                                    _ => "PDF, Office, texto, hojas de cálculo e imágenes",
                                },
                            );
                            ui.add_space(20.);
                        });
                    });
            } else {
                list_files(ui, &mut self.selections[i], merge);
            }
        });
        if let (Some(path), Some(runner)) = (audit, self.runner.clone()) {
            self.auditing = true;
            self.background(ui.ctx(), move || {
                Event::Audit(
                    runner
                        .pdf_inspect(&path)
                        .map(|o| o.data)
                        .map_err(|e| e.to_string()),
                )
            });
        }
        if self.runner.is_none() && !self.detecting {
            if ui.button("Configurar el motor").clicked() {
                self.tab = Tab::Diagnostics;
            }
            return;
        }
        let s = &mut self.selections[i];
        if s.files.is_empty() && tab != Tab::Pdf {
            ui.add_space(12.);
            if tab == Tab::Convert && !self.detecting {
                ui.label(RichText::new("Conversiones disponibles").strong());
                ui.add_space(3.);
                egui::Grid::new("routes").spacing([24., 6.]).show(ui, |ui| {
                    for (source, targets) in &self.caps.conversions {
                        ui.colored_label(ACCENT, source.to_uppercase());
                        ui.colored_label(
                            MUTED,
                            targets
                                .iter()
                                .map(|t| format_name(t))
                                .collect::<Vec<_>>()
                                .join("   ·   "),
                        );
                        ui.end_row();
                    }
                });
            }
            return;
        }
        ui.add_space(9.);
        let p = &mut self.config.presets;
        let mut runnable = self.runner.is_some()
            && !self.detecting
            && self.pending_input == 0
            && self.incoming.is_empty()
            && !s.files.is_empty();
        let mut submit = false;
        let mut op = "convert".to_string();
        card_frame(ui, |ui| {
            ui.label(RichText::new("Opciones").strong().size(16.));
            if tab != Tab::Pdf {
                let mut targets = self.caps.common_targets(&s.files);
                if tab == Tab::Images {
                    targets.sort_by_key(|t| *t != "pdf");
                }
                if !targets.contains(&s.target.as_str()) {
                    s.target = targets.first().copied().unwrap_or_default().into();
                }
                if targets.is_empty() {
                    ui.colored_label(WARNING,"No hay un formato de salida común. Separa los archivos por tipo o revisa el motor.");
                    runnable = false;
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Convertir a");
                        for t in targets {
                            ui.selectable_value(&mut s.target, t.into(), format_name(t));
                        }
                    });
                }
                if tab == Tab::Images && s.target == "pdf" {
                    op = "from-images".into();
                }
            } else {
                op = s.opts.tool.clone();
                if !self.caps.pdf_tools.contains(&op) {
                    runnable = false;
                    ui.colored_label(
                        WARNING,
                        "Esta herramienta requiere módulos adicionales. Revisa el diagnóstico.",
                    );
                }
                if merge && s.files.len() < 2 {
                    runnable = false;
                }
            }
            s.opts.controls(ui, tab, p, &self.caps, &s.files, &s.target);
        });
        ui.add_space(9.);
        let combined = merge || op == "from-images";
        card_frame(ui, |ui| {
            ui.label(RichText::new("Destino").strong().size(16.));
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut p.output_dir)
                        .desired_width(340.)
                        .hint_text("Junto a cada original"),
                );
                if ui.button("Elegir carpeta…").clicked() {
                    if let Some(d) = FileDialog::new().pick_folder() {
                        p.output_dir = d.display().to_string();
                    }
                }
                if !p.output_dir.is_empty() && ui.button("Restablecer").clicked() {
                    p.output_dir.clear();
                }
            });
            if combined || s.files.len() == 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Nombre sin extensión");
                    ui.add(
                        egui::TextEdit::singleline(&mut s.name)
                            .hint_text("Automático")
                            .desired_width(220.),
                    );
                });
            }
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                submit = primary(ui, runnable, "Añadir a la cola");
                ui.colored_label(MUTED, "Se crearán copias con nombres únicos.");
            });
        });
        if submit {
            match self.enqueue(&op, combined) {
                Ok(()) => {
                    self.error.clear();
                    self.save();
                    self.tab = Tab::History;
                    ui.ctx().request_repaint();
                }
                Err(e) => self.error = e,
            }
        }
    }

    pub(super) fn enqueue(&mut self, op: &str, combined: bool) -> Result<(), String> {
        let selection = &mut self.selections[self.tab as usize];
        let opts = &mut selection.opts;
        let p = &self.config.presets;
        let files = &selection.files;
        if matches!(op, "protect" | "unlock") && opts.password.is_empty() {
            return Err("Escribe la contraseña.".into());
        }
        if matches!(op, "delete" | "reorder") && opts.pages.trim().is_empty() {
            return Err("Escribe las páginas correspondientes.".into());
        }
        for f in files {
            if let Some(total) = f.pages {
                if op == "merge" {
                    pages(&f.range, total)?;
                }
                if matches!(
                    op,
                    "delete" | "rotate" | "reorder" | "split" | "watermark" | "stamp-sign"
                ) || (op == "convert"
                    && matches!(
                        selection.target.as_str(),
                        "png" | "jpg" | "webp" | "txt" | "md" | "ocr"
                    ))
                {
                    pages(&opts.pages, total)?;
                }
            }
        }
        let options = opts.payload(op, p, files);
        self.selected = self.batch.entries().len();
        for group in files.chunks(if combined { files.len() } else { 1 }) {
            self.batch.enqueue(Job {
                operation: op.into(),
                target: selection.target.clone(),
                inputs: group.iter().map(|f| f.path.clone()).collect(),
                output_dir: path_value(&p.output_dir),
                name: ((combined || files.len() == 1) && !selection.name.trim().is_empty())
                    .then(|| selection.name.trim().into()),
                options: options.clone(),
            });
        }
        opts.password.clear();
        opts.owner.clear();
        Ok(())
    }
}

fn title_for(entry: &Entry) -> String {
    match entry.job.operation.as_str() {
        "convert" => format_name(&entry.job.target),
        "from-images" => "Imágenes a PDF".into(),
        key => PDF_TOOLS
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .unwrap_or(key)
            .into(),
    }
}

impl DocBridgeApp {
    pub(super) fn history(&mut self, ui: &mut Ui) {
        let failed = self
            .batch
            .entries()
            .iter()
            .any(|r| r.status == Status::Failed);
        let count = self.batch.entries().len();
        let completed = self
            .batch
            .entries()
            .iter()
            .filter(|r| r.status == Status::Completed)
            .count();
        ui.horizontal_wrapped(|ui| {
            badge(
                ui,
                &format!("{completed} de {count} completados"),
                ACCENT,
                ACCENT_SOFT,
            );
            if ui
                .add_enabled(self.batch.running(), egui::Button::new("Cancelar lote"))
                .clicked()
            {
                self.batch.cancel(true);
            }
            if ui
                .add_enabled(
                    failed && self.runner.is_some(),
                    egui::Button::new("Reintentar fallidos"),
                )
                .clicked()
            {
                self.batch.retry_failed();
                ui.ctx().request_repaint();
            }
            if ui
                .add_enabled(
                    !self.batch.running(),
                    egui::Button::new("Limpiar historial"),
                )
                .clicked()
            {
                self.batch.clear_finished();
                self.selected = 0;
            }
        });
        if self.batch.entries().is_empty() {
            ui.add_space(15.);
            ui.colored_label(
                MUTED,
                "La cola está vacía. Arrastra documentos para empezar.",
            );
            return;
        }
        ui.add_space(10.);
        let rows = self.batch.entries();
        egui::ScrollArea::vertical()
            .id_salt("queue")
            .max_height(280.)
            .show_rows(ui, 32., rows.len(), |ui, range| {
                for i in range {
                    let row = &rows[i];
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            let mut name = file_name_or_full(&row.job.inputs[0]);
                            if row.job.inputs.len() > 1 {
                                name.push_str(&format!(" +{}", row.job.inputs.len() - 1));
                            }
                            let width = (ui.available_width() - 400.).max(120.);
                            if ui
                                .add_sized(
                                    [width, 28.],
                                    egui::SelectableLabel::new(self.selected == i, name),
                                )
                                .clicked()
                            {
                                self.selected = i;
                            }
                            ui.add_sized([145., 26.], egui::Label::new(title_for(row)).truncate());
                            ui.add(
                                egui::ProgressBar::new(row.percent as f32 / 100.)
                                    .desired_width(100.)
                                    .show_percentage(),
                            );
                            let (fg, bg) = match row.status {
                                Status::Failed => (DANGER, DANGER_BG),
                                Status::Completed => (SUCCESS, SUCCESS_BG),
                                Status::Cancelled => (WARNING, WARNING_BG),
                                _ => (ACCENT, ACCENT_SOFT),
                            };
                            badge(ui, row.status.label(), fg, bg);
                        })
                    });
                }
            });
        if let Some(row) = rows.get(self.selected) {
            ui.add_space(12.);
            let mut report = None;
            card_frame(ui, |ui| {
                ui.label(RichText::new(row.job.inputs[0].display().to_string()).strong());
                if !row.message.is_empty() {
                    ui.colored_label(
                        if row.status == Status::Failed {
                            DANGER
                        } else {
                            TEXT
                        },
                        &row.message,
                    );
                }
                for w in &row.warnings {
                    ui.colored_label(WARNING, w);
                }
                if !row.detail.is_empty() {
                    ui.collapsing("Ver detalle técnico", |ui| ui.monospace(&row.detail));
                }
                if row.before > 0 {
                    let saved = row.before as f64 - row.after as f64;
                    ui.label(format!(
                        "{}  →  {}     ·     {}  {:.3} MB  ({:.1} %)",
                        format_bytes(row.before),
                        format_bytes(row.after),
                        if saved >= 0. { "Ahorro" } else { "Aumento" },
                        saved.abs() / 1048576.,
                        100. * saved.abs() / row.before as f64
                    ));
                }
                if let Some(first) = row.outputs.first() {
                    if ui.button("Abrir carpeta").clicked() {
                        if let Err(e) = open_containing_folder(first) {
                            self.error = e;
                        }
                    }
                }
                egui::ScrollArea::vertical()
                    .id_salt("outputs")
                    .max_height(195.)
                    .show_rows(ui, 30., row.outputs.len(), |ui, range| {
                        for i in range {
                            let path = &row.outputs[i];
                            ui.horizontal(|ui| {
                                if ui.button("Abrir archivo").clicked() {
                                    if let Err(e) = open_file(path) {
                                        self.error = e;
                                    }
                                }
                                if path.extension().is_some_and(|ext| ext == "txt")
                                    && ui.button("Ver texto").clicked()
                                {
                                    report = Some(path.clone());
                                }
                                ui.add(egui::Label::new(file_name_or_full(path)).truncate())
                                    .on_hover_text(path.display().to_string());
                            });
                        }
                    });
            });
            if let Some(path) = report {
                self.background(ui.ctx(), move || {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    let result = std::fs::File::open(path)
                        .and_then(|f| f.take(128 * 1024).read_to_end(&mut bytes));
                    Event::Report(
                        result
                            .map(|_| String::from_utf8_lossy(&bytes).into_owned())
                            .map_err(|e| e.to_string()),
                    )
                });
            }
        }
    }

    pub(super) fn diagnostics(&mut self, ui: &mut Ui) {
        card_frame(ui, |ui| {
            ui.label(RichText::new("Configuración local").strong().size(16.));
            for (label, path) in [("Python", &mut self.python), ("Motor", &mut self.engine)] {
                ui.horizontal_wrapped(|ui| {
                    ui.add_sized([64., 24.], egui::Label::new(label));
                    ui.add(
                        egui::TextEdit::singleline(path)
                            .desired_width(380.)
                            .hint_text("Detección automática"),
                    );
                    if ui.button("Examinar…").clicked() {
                        if let Some(p) = FileDialog::new().pick_file() {
                            *path = p.display().to_string();
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                let enabled = !self.detecting && !self.batch.running();
                if primary(ui, enabled, "Guardar y volver a detectar") {
                    self.config.python_path = path_value(&self.python);
                    self.config.engine_path = path_value(&self.engine);
                    self.detect(ui.ctx());
                    self.save();
                }
                if ui
                    .add_enabled(enabled, egui::Button::new("Restaurar automático"))
                    .clicked()
                {
                    self.python.clear();
                    self.engine.clear();
                    self.config.python_path = None;
                    self.config.engine_path = None;
                    self.detect(ui.ctx());
                    self.save();
                }
            });
            if let Some(env) = &self.env {
                for (key, value) in [
                    ("Python", env.python_path.as_deref()),
                    ("Motor", env.engine_path.as_deref()),
                    ("Ajustes", Some(env.config_file.as_path())),
                ] {
                    ui.colored_label(
                        MUTED,
                        format!(
                            "{key}    {}",
                            value.map_or_else(
                                || "No encontrado".into(),
                                |p| p.display().to_string()
                            )
                        ),
                    );
                }
            }
        });
        ui.add_space(10.);
        let caps = &self.caps;
        card_frame(ui, |ui| {
            ui.label(RichText::new("Bibliotecas de Python").strong().size(16.));
            ui.horizontal_wrapped(|ui| {
                for (name, found) in &caps.modulos {
                    if *found {
                        badge(ui, name, SUCCESS, SUCCESS_BG);
                    } else {
                        badge(ui, &format!("{name} · ausente"), WARNING, WARNING_BG);
                    }
                }
            });
            ui.add_space(8.);
            ui.label(RichText::new("Herramientas opcionales").strong().size(16.));
            let apps = &caps.office.office_com;
            egui::Grid::new("diagnosis")
                .spacing([25., 8.])
                .show(ui, |ui| {
                    for (name, found) in [
                        ("LibreOffice", caps.office.libreoffice.is_some()),
                        ("Pandoc", caps.pandoc.is_some()),
                        ("Word COM", caps.office.pywin32 && apps.word),
                        ("PowerPoint COM", caps.office.pywin32 && apps.powerpoint),
                        ("Excel COM", caps.office.pywin32 && apps.excel),
                        ("Tesseract", caps.tesseract.is_some()),
                    ] {
                        ui.label(name);
                        if found {
                            ui.colored_label(SUCCESS, "Detectado");
                        } else {
                            ui.colored_label(MUTED, "No disponible");
                        }
                        ui.end_row();
                    }
                    ui.label("Idiomas OCR");
                    ui.label(if caps.languages.is_empty() {
                        "Ninguno".into()
                    } else {
                        caps.languages.join(", ")
                    });
                    ui.end_row();
                });
            ui.add_space(6.);
            ui.colored_label(MUTED,"Instala las dependencias de engine/requirements.txt en el intérprete seleccionado. Para PDF a DOCX y Office COM consulta requirements-optional.txt.");
        });
    }
}
