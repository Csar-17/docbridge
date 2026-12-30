use super::*;
use docbridge_core::Presets;
use serde_json::{json, Value};

pub const PDF_TOOLS: &[(&str, &str)] = &[
    ("merge", "Unir"),
    ("split", "Dividir / Extraer"),
    ("rotate", "Rotar"),
    ("reorder", "Reordenar"),
    ("delete", "Eliminar páginas"),
    ("replace", "Reemplazar"),
    ("compress", "Comprimir"),
    ("protect", "Proteger"),
    ("unlock", "Desbloquear"),
    ("watermark", "Marca de agua"),
    ("page-numbers", "Numerar"),
    ("clean", "Limpiar metadatos"),
    ("stamp-sign", "Estampar firma"),
    ("redact", "Censurar"),
];

pub struct Options {
    pub tool: String,
    pub pages: String,
    every: u32,
    degrees: u32,
    pub sheet: String,
    text: String,
    opacity: f32,
    angle: f32,
    size: f32,
    position: String,
    template: String,
    start: u32,
    num_size: f32,
    pub password: String,
    pub owner: String,
    pub extra: String,
    page: u32,
    source_page: u32,
    x: f32,
    y: f32,
    width: f32,
    threshold: u8,
    transparent: bool,
    clean: bool,
    advanced: bool,
    max_px: u32,
    compression_quality: u8,
    terms: String,
    stream_tables: bool,
    keep_bullets: bool,
    invert: bool,
    single_sheet: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            tool: "merge".into(),
            pages: String::new(),
            every: 0,
            degrees: 90,
            sheet: String::new(),
            text: "CONFIDENCIAL".into(),
            opacity: 0.22,
            angle: 45.,
            size: 44.,
            position: "der".into(),
            template: "{n} / {total}".into(),
            start: 1,
            num_size: 10.,
            password: String::new(),
            owner: String::new(),
            extra: String::new(),
            page: 1,
            source_page: 1,
            x: 0.68,
            y: 0.8,
            width: 0.22,
            threshold: 215,
            transparent: true,
            clean: true,
            advanced: false,
            max_px: 1600,
            compression_quality: 78,
            terms: String::new(),
            stream_tables: false,
            keep_bullets: false,
            invert: false,
            single_sheet: false,
        }
    }
}

fn choose(ui: &mut Ui, label: &str, selected: &mut String, items: &[(&str, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        for &(value, name) in items {
            ui.selectable_value(selected, value.into(), name);
        }
    });
}

fn number(ui: &mut Ui, label: &str, val: &mut u32, range: std::ops::RangeInclusive<u32>) {
    ui.label(label);
    ui.add(egui::DragValue::new(val).range(range));
}

pub fn format_name(t: &str) -> String {
    if t == "ocr" {
        "TXT (OCR)".into()
    } else {
        t.to_uppercase()
    }
}

impl Options {
    fn ranges(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Páginas");
            ui.add(
                egui::TextEdit::singleline(&mut self.pages)
                    .hint_text("Todas")
                    .desired_width(200.),
            );
            ui.colored_label(MUTED, "Ej. 1-3, 5, 8-10 o 4-1");
        });
    }
    fn pdf(&mut self, ui: &mut Ui, p: &mut Presets) {
        if matches!(
            self.tool.as_str(),
            "split" | "rotate" | "delete" | "reorder" | "watermark" | "stamp-sign"
        ) {
            self.ranges(ui);
        }
        match self.tool.as_str() {
            "merge" => {
                ui.label("Usa las flechas para ordenar los PDF y escribe un rango junto a cada uno si lo necesitas.");
            }
            "split" => {
                ui.horizontal_wrapped(|ui| {
                    number(ui, "Páginas por archivo", &mut self.every, 0..=100000);
                    ui.colored_label(MUTED, "0 para una sola salida, 1 para separar cada página.");
                });
            }
            "delete" => {
                ui.label("Se quitarán las páginas indicadas de la copia.");
            }
            "reorder" => {
                ui.label("Incluye cada página una vez en el nuevo orden.");
            }
            "rotate" => {
                ui.horizontal(|ui| {
                    for n in [90, 180, 270] {
                        ui.selectable_value(&mut self.degrees, n, format!("{n}°"));
                    }
                });
            }
            "compress" => {
                choose(
                    ui,
                    "Perfil",
                    &mut p.profile,
                    &[
                        ("suave", "Suave · sin pérdida"),
                        ("equilibrado", "Equilibrado"),
                        ("fuerte", "Fuerte"),
                    ],
                );
                if p.profile != "suave" {
                    ui.checkbox(
                        &mut self.advanced,
                        "Personalizar la recompresión de imágenes",
                    );
                    if self.advanced {
                        ui.horizontal(|ui| {
                            number(ui, "Lado máximo (px)", &mut self.max_px, 100..=12000);
                            ui.add(
                                egui::Slider::new(&mut self.compression_quality, 1..=100)
                                    .text("Calidad"),
                            );
                        });
                    }
                }
                ui.checkbox(&mut self.clean, "Quitar metadatos");
            }
            "clean" => {
                ui.label("Borra los metadatos del documento y el XML asociado. El contenido visible se conserva.");
            }
            "watermark" => {
                ui.horizontal(|ui| {
                    ui.label("Texto");
                    ui.text_edit_singleline(&mut self.text);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Slider::new(&mut self.opacity, 0.01..=1.).text("Opacidad"));
                    ui.add(egui::Slider::new(&mut self.angle, -180.0..=180.).text("Ángulo"));
                    ui.add(egui::Slider::new(&mut self.size, 6.0..=150.).text("Tamaño"));
                });
            }
            "page-numbers" => {
                choose(
                    ui,
                    "Posición",
                    &mut self.position,
                    &[
                        ("izq", "Izquierda"),
                        ("centro", "Centro"),
                        ("der", "Derecha"),
                    ],
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label("Formato");
                    ui.add(egui::TextEdit::singleline(&mut self.template).desired_width(140.));
                    number(ui, "Desde página", &mut self.start, 1..=100000);
                    ui.add(egui::Slider::new(&mut self.num_size, 6.0..=16.).text("Tamaño"));
                });
            }
            "protect" | "unlock" => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(if self.tool == "unlock" {
                        "Contraseña actual"
                    } else {
                        "Nueva contraseña"
                    });
                    ui.add(egui::TextEdit::singleline(&mut self.password).password(true));
                    if self.tool == "protect" {
                        ui.label("Propietario");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.owner)
                                .password(true)
                                .hint_text("Opcional"),
                        );
                    }
                });
            }
            "redact" => {
                ui.label(
                    "Términos a censurar, uno por línea. Solo funciona con texto seleccionable.",
                );
                ui.add(egui::TextEdit::multiline(&mut self.terms).desired_rows(3));
                ui.checkbox(&mut self.clean, "Quitar metadatos");
            }
            "replace" | "stamp-sign" => {
                let replace = self.tool == "replace";
                ui.horizontal_wrapped(|ui| {
                    ui.label(if replace {
                        "PDF de origen"
                    } else {
                        "Firma visual PNG"
                    });
                    ui.text_edit_singleline(&mut self.extra);
                    if ui.button("Examinar…").clicked() {
                        if let Some(path) = FileDialog::new().pick_file() {
                            self.extra = path.display().to_string();
                        }
                    }
                });
                if replace {
                    ui.horizontal(|ui| {
                        number(ui, "Página a sustituir", &mut self.page, 1..=100000);
                        number(ui, "Página de origen", &mut self.source_page, 1..=100000);
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::Slider::new(&mut self.x, 0.0..=1.).text("X"));
                        ui.add(egui::Slider::new(&mut self.y, 0.0..=1.).text("Y"));
                        ui.add(egui::Slider::new(&mut self.width, 0.01..=1.).text("Ancho"));
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.transparent, "Quitar fondo blanco");
                        ui.add(egui::Slider::new(&mut self.threshold, 1..=255).text("Umbral"));
                    });
                }
            }
            _ => {}
        }
    }

    pub fn controls(
        &mut self,
        ui: &mut Ui,
        tab: Tab,
        p: &mut Presets,
        caps: &Capabilities,
        files: &[FileInfo],
        target: &str,
    ) {
        if tab == Tab::Pdf {
            self.pdf(ui, p);
            return;
        }
        let any = |ext: &str| files.iter().any(|f| f.format == ext);
        let has_images = files
            .iter()
            .any(|f| matches!(f.format.as_str(), "png" | "jpg" | "webp" | "bmp" | "tiff"));
        let raster = matches!(target, "jpg" | "webp" | "png" | "tiff");
        if (any("pdf") && (raster || matches!(target, "txt" | "md" | "ocr")))
            || (any("pptx") && raster)
        {
            self.ranges(ui);
        }
        if (any("pdf") || any("pptx")) && raster {
            ui.horizontal_wrapped(|ui| {
                ui.label("Resolución");
                for n in [100, 150, 200, 300] {
                    ui.selectable_value(&mut p.dpi, n, format!("{n} DPI"));
                }
            });
        }
        if any("pdf") {
            match target {
                "docx" => {
                    ui.checkbox(&mut self.stream_tables, "Detectar tablas sin bordes");
                    ui.checkbox(&mut self.keep_bullets, "Conservar viñetas originales");
                }
                "pptx" => {
                    ui.checkbox(&mut self.invert, "Invertir rotación de imágenes");
                }
                "xlsx" => {
                    ui.checkbox(&mut self.single_sheet, "Reunir tablas en una hoja");
                }
                _ => {}
            }
        }
        if target == "ocr" {
            if !caps.languages.contains(&p.language) {
                p.language = caps.languages.first().cloned().unwrap_or_default();
            }
            ui.horizontal(|ui| {
                ui.label("Idioma OCR");
                for lang in &caps.languages {
                    ui.selectable_value(&mut p.language, lang.clone(), lang);
                }
            });
        }
        if has_images && target == "pdf" {
            choose(
                ui,
                "Papel",
                &mut p.paper,
                &[("auto", "Auto"), ("a4", "A4"), ("letter", "Carta")],
            );
            choose(
                ui,
                "Orientación",
                &mut p.orientation,
                &[
                    ("auto", "Auto"),
                    ("portrait", "Vertical"),
                    ("landscape", "Horizontal"),
                ],
            );
            ui.horizontal(|ui| number(ui, "Margen (mm)", &mut p.margin, 0..=100));
        }
        if raster && (has_images || target != "png") {
            ui.horizontal_wrapped(|ui| {
                if matches!(target, "jpg" | "webp") {
                    ui.add(egui::Slider::new(&mut p.quality, 1..=100).text("Calidad"));
                }
                if has_images {
                    number(ui, "Ancho máximo (0 conserva)", &mut p.max_width, 0..=50000);
                    ui.checkbox(&mut p.strip_exif, "Eliminar EXIF");
                }
            });
        }
        if any("xlsx") || any("ods") {
            let names = &files
                .iter()
                .find(|f| !f.sheets.is_empty())
                .map(|f| f.sheets.as_slice())
                .unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                ui.label("Hoja");
                egui::ComboBox::from_id_salt("sheet")
                    .selected_text(if self.sheet.is_empty() {
                        "Todas"
                    } else {
                        &self.sheet
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.sheet, String::new(), "Todas");
                        for name in *names {
                            ui.selectable_value(&mut self.sheet, name.clone(), name);
                        }
                    });
                if !self.sheet.is_empty() {
                    ui.colored_label(MUTED, "El mismo nombre se aplicará al lote.");
                }
            });
        }
        if any("csv") || target == "csv" {
            choose(
                ui,
                "Delimitador CSV",
                &mut p.delimiter,
                &[
                    (",", "Coma"),
                    (";", "Punto y coma"),
                    ("\t", "Tabulador"),
                    ("|", "Barra vertical"),
                ],
            );
        }
        if (target == "pdf" || (any("pptx") && raster))
            && [
                "docx", "pptx", "xlsx", "ods", "xls", "doc", "ppt", "odp", "odt", "rtf",
            ]
            .iter()
            .any(|s| any(s))
        {
            let mut engines = vec![("auto", "Automático")];
            let office = &caps.office;
            let apps = &office.office_com;
            let native = files.iter().all(|f| match f.format.as_str() {
                "docx" | "doc" | "odt" | "rtf" => apps.word,
                "pptx" | "ppt" | "odp" => apps.powerpoint,
                "xlsx" | "xls" | "ods" => apps.excel,
                _ => true,
            });
            if native && office.pywin32 {
                engines.push(("office", "Microsoft Office"));
            }
            if office.libreoffice.is_some() {
                engines.push(("libreoffice", "LibreOffice"));
            }
            if !engines.iter().any(|(id, _)| *id == p.backend) {
                p.backend = "auto".into();
            }
            if engines.len() > 1 {
                choose(ui, "Motor", &mut p.backend, &engines);
            }
            if target == "pdf" && (any("xlsx") || any("ods")) {
                ui.colored_label(MUTED,"Con hoja seleccionada se exportan sus valores. Office o LibreOffice conservan el diseño del libro completo.");
            }
        }
    }

    pub fn payload(&self, op: &str, p: &Presets, files: &[FileInfo]) -> Value {
        let mut v = serde_json::to_value(p).unwrap();
        let map = v.as_object_mut().unwrap();
        map.remove("output_dir");
        map.insert("pages".into(), json!(self.pages));
        let specific = match op {
            "merge" => json!({"ranges":files.iter().map(|f| &f.range).collect::<Vec<_>>()}),
            "split" => json!({"every":self.every}),
            "rotate" => json!({"degrees":self.degrees}),
            "watermark" => {
                json!({"text":self.text,"opacity":self.opacity,"size":self.size,"angle":self.angle})
            }
            "page-numbers" => {
                json!({"position":self.position,"template":self.template,"start":self.start,"size":self.num_size})
            }
            "compress" => {
                json!({"clean":self.clean,"max_px":self.advanced.then_some(self.max_px),"compression_quality":self.advanced.then_some(self.compression_quality)})
            }
            "replace" => {
                json!({"extra":self.extra,"page":self.page,"source_page":self.source_page})
            }
            "stamp-sign" => {
                json!({"extra":self.extra,"x":self.x,"y":self.y,"width":self.width,"transparent":self.transparent,"threshold":self.threshold})
            }
            "redact" => {
                json!({"terms":self.terms.lines().map(str::trim).collect::<Vec<_>>(),"clean":self.clean})
            }
            "protect" | "unlock" => json!({"password":self.password,"owner_password":self.owner}),
            _ => {
                json!({"sheet":self.sheet,"stream_tables":self.stream_tables,"keep_bullets":self.keep_bullets,
                "invert":self.invert,"single_sheet":self.single_sheet})
            }
        };
        map.extend(specific.as_object().unwrap().clone());
        v
    }
}
