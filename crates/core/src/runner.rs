//! Ejecución silenciosa del motor Python y helpers de apertura en Windows.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use serde::de::DeserializeOwned;

use crate::models::{
    ConvertReportResult, HealthReport, OfficeToPdfRequest, OfficeToPdfResult, PdfBasicOutputResult,
    PdfCompressRequest, PdfCompressResult, PdfFromImagesRequest, PdfFromImagesResult,
    PdfInspectResult, PdfMergeRequest, PdfMergeResult, PdfPageNumbersRequest, PdfPagesOutputResult,
    PdfProtectRequest, PdfProtectResult, PdfRedactRequest, PdfRedactResult, PdfReplaceRequest,
    PdfReplaceResult, PdfRotateRequest, PdfRotateResult, PdfSplitRequest, PdfSplitResult,
    PdfStampSignRequest, PdfStampSignResult, PdfToDocxRequest, PdfToImagesRequest,
    PdfToImagesResult, PdfToPptxRequest, PdfToXlsxRequest, PdfToXlsxResult, PdfUnlockRequest,
    PdfWatermarkRequest,
};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct EngineOutput<T> {
    pub data: T,
    pub stderr_log: String,
}

#[derive(Debug, Clone)]
pub struct EngineError {
    pub message: String,
    pub stderr_log: String,
    pub exit_code: Option<i32>,
}

impl EngineError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            stderr_log: String::new(),
            exit_code: None,
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for EngineError {}

#[derive(Debug, Clone)]
pub struct EngineRunner {
    pub python_path: PathBuf,
    pub engine_path: PathBuf,
}

impl EngineRunner {
    pub fn new(python_path: PathBuf, engine_path: PathBuf) -> Self {
        Self {
            python_path,
            engine_path,
        }
    }

    pub fn health(&self) -> Result<EngineOutput<HealthReport>, EngineError> {
        self.run_typed(&[OsString::from("health")])
    }

    pub fn capabilities(&self) -> Result<EngineOutput<crate::Capabilities>, EngineError> {
        self.run_typed(&[OsString::from("capabilities")])
    }

    pub fn inspect(&self, files: &[PathBuf]) -> Result<Vec<crate::FileInfo>, EngineError> {
        #[derive(serde::Deserialize)]
        struct Report {
            files: Vec<crate::FileInfo>,
        }
        let input = serde_json::to_vec(files).map_err(|e| EngineError::new(e.to_string()))?;
        self.run_input::<Report>(&["inspect".into()], Some(input))
            .map(|r| r.data.files)
    }

    pub fn pdf_to_docx(
        &self,
        req: &PdfToDocxRequest,
    ) -> Result<EngineOutput<ConvertReportResult>, EngineError> {
        let mut args = vec![
            OsString::from("pdf-to-docx"),
            req.pdf.as_os_str().to_os_string(),
        ];
        if let Some(out) = &req.salida {
            args.push(out.as_os_str().to_os_string());
        }
        if req.con_tablas_stream {
            args.push(OsString::from("--con-tablas-stream"));
        }
        if req.sin_limpiar_vinetas {
            args.push(OsString::from("--sin-limpiar-vinetas"));
        }
        self.run_typed(&args)
    }

    pub fn pdf_to_pptx(
        &self,
        req: &PdfToPptxRequest,
    ) -> Result<EngineOutput<ConvertReportResult>, EngineError> {
        let mut args = vec![
            OsString::from("pdf-to-pptx"),
            req.pdf.as_os_str().to_os_string(),
        ];
        if let Some(out) = &req.salida {
            args.push(out.as_os_str().to_os_string());
        }
        if req.invertir_rotacion_img {
            args.push(OsString::from("--invertir-rotacion-img"));
        }
        self.run_typed(&args)
    }

    pub fn pdf_to_xlsx(
        &self,
        req: &PdfToXlsxRequest,
    ) -> Result<EngineOutput<PdfToXlsxResult>, EngineError> {
        let mut args = vec![
            OsString::from("pdf-to-xlsx"),
            req.pdf.as_os_str().to_os_string(),
        ];
        if let Some(out) = &req.salida {
            args.push(out.as_os_str().to_os_string());
        }
        if req.una_hoja {
            args.push(OsString::from("--una-hoja"));
        }
        self.run_typed(&args)
    }

    pub fn office_to_pdf(
        &self,
        req: &OfficeToPdfRequest,
    ) -> Result<EngineOutput<OfficeToPdfResult>, EngineError> {
        let mut args = vec![
            OsString::from("office-to-pdf"),
            req.entrada.as_os_str().to_os_string(),
        ];
        if let Some(out) = &req.salida {
            args.push(out.as_os_str().to_os_string());
        }
        args.push(OsString::from("--motor"));
        args.push(OsString::from(req.motor.as_cli_str()));
        self.run_typed(&args)
    }

    pub fn pdf_inspect(&self, pdf: &Path) -> Result<EngineOutput<PdfInspectResult>, EngineError> {
        let args = vec![
            OsString::from("pdf"),
            OsString::from("inspect"),
            pdf.as_os_str().to_os_string(),
        ];
        self.run_typed(&args)
    }

    pub fn pdf_merge(
        &self,
        req: &PdfMergeRequest,
    ) -> Result<EngineOutput<PdfMergeResult>, EngineError> {
        let mut args = vec![
            OsString::from("pdf"),
            OsString::from("merge"),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
        ];
        for file in &req.archivos {
            args.push(file.as_os_str().to_os_string());
        }
        self.run_typed(&args)
    }

    pub fn pdf_split(
        &self,
        req: &PdfSplitRequest,
    ) -> Result<EngineOutput<PdfSplitResult>, EngineError> {
        let mut args = vec![
            OsString::from("pdf"),
            OsString::from("split"),
            req.pdf.as_os_str().to_os_string(),
            OsString::from(format!("--paginas={}", req.paginas)),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
        ];
        if req.por_pagina {
            args.push(OsString::from("--por-pagina"));
        }
        self.run_typed(&args)
    }

    pub fn pdf_replace(
        &self,
        req: &PdfReplaceRequest,
    ) -> Result<EngineOutput<PdfReplaceResult>, EngineError> {
        let args = vec![
            OsString::from("pdf"),
            OsString::from("replace"),
            req.base.as_os_str().to_os_string(),
            OsString::from("--pagina"),
            OsString::from(req.pagina.to_string()),
            OsString::from("--con"),
            req.con.as_os_str().to_os_string(),
            OsString::from("--pagina-origen"),
            OsString::from(req.pagina_origen.to_string()),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
        ];
        self.run_typed(&args)
    }

    pub fn pdf_rotate(
        &self,
        req: &PdfRotateRequest,
    ) -> Result<EngineOutput<PdfRotateResult>, EngineError> {
        let args = vec![
            OsString::from("pdf"),
            OsString::from("rotate"),
            req.pdf.as_os_str().to_os_string(),
            OsString::from("--grados"),
            OsString::from(req.grados.as_u16().to_string()),
            OsString::from(format!("--paginas={}", req.paginas)),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
        ];
        self.run_typed(&args)
    }

    pub fn pdf_compress(
        &self,
        req: &PdfCompressRequest,
    ) -> Result<EngineOutput<PdfCompressResult>, EngineError> {
        let mut args = vec![
            OsString::from("pdf"),
            OsString::from("compress"),
            req.pdf.as_os_str().to_os_string(),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
            OsString::from("--modo"),
            OsString::from(req.modo.as_cli_str()),
            OsString::from("--max-px"),
            OsString::from(req.max_px.to_string()),
            OsString::from("--calidad"),
            OsString::from(req.calidad.to_string()),
        ];
        if req.limpiar_meta {
            args.push(OsString::from("--limpiar-meta"));
        }
        self.run_typed(&args)
    }

    pub fn pdf_stamp_sign(
        &self,
        req: &PdfStampSignRequest,
    ) -> Result<EngineOutput<PdfStampSignResult>, EngineError> {
        let mut args = vec![
            OsString::from("pdf"),
            OsString::from("stamp-sign"),
            req.pdf.as_os_str().to_os_string(),
            OsString::from("--firma"),
            req.firma.as_os_str().to_os_string(),
            OsString::from(format!("--paginas={}", req.paginas)),
            OsString::from("--pos-x"),
            OsString::from(format!("{:.4}", req.pos_x)),
            OsString::from("--pos-y"),
            OsString::from(format!("{:.4}", req.pos_y)),
            OsString::from("--ancho-pct"),
            OsString::from(format!("{:.4}", req.ancho_pct)),
            OsString::from("--umbral"),
            OsString::from(req.umbral.to_string()),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
        ];
        if req.quitar_fondo {
            args.push(OsString::from("--quitar-fondo"));
        }
        self.run_typed(&args)
    }

    pub fn pdf_watermark(
        &self,
        req: &PdfWatermarkRequest,
    ) -> Result<EngineOutput<PdfPagesOutputResult>, EngineError> {
        let args = vec![
            OsString::from("pdf"),
            OsString::from("watermark"),
            req.pdf.as_os_str().to_os_string(),
            OsString::from(format!("--texto={}", req.texto)),
            OsString::from(format!("--paginas={}", req.paginas)),
            OsString::from("--tamano"),
            OsString::from(format!("{:.2}", req.tamano)),
            OsString::from("--angulo"),
            OsString::from(format!("{:.2}", req.angulo)),
            OsString::from("--opacidad"),
            OsString::from(format!("{:.3}", req.opacidad)),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
        ];
        self.run_typed(&args)
    }

    pub fn pdf_page_numbers(
        &self,
        req: &PdfPageNumbersRequest,
    ) -> Result<EngineOutput<PdfPagesOutputResult>, EngineError> {
        let args = vec![
            OsString::from("pdf"),
            OsString::from("page-numbers"),
            req.pdf.as_os_str().to_os_string(),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
            OsString::from("--posicion"),
            OsString::from(req.posicion.as_cli_str()),
            OsString::from(format!("--formato={}", req.formato)),
            OsString::from("--desde"),
            OsString::from(req.desde.to_string()),
            OsString::from("--tamano"),
            OsString::from(format!("{:.2}", req.tamano)),
        ];
        self.run_typed(&args)
    }

    pub fn pdf_protect(
        &self,
        req: &PdfProtectRequest,
    ) -> Result<EngineOutput<PdfProtectResult>, EngineError> {
        let args = [
            "pdf".into(),
            "protect".into(),
            req.pdf.clone().into_os_string(),
            "-o".into(),
            req.salida.clone().into_os_string(),
            "--password-stdin".into(),
        ];
        let input =
            serde_json::json!({"password":req.password, "owner_password":req.owner_password});
        self.run_input(&args, Some(input.to_string().into_bytes()))
    }

    pub fn pdf_unlock(
        &self,
        req: &PdfUnlockRequest,
    ) -> Result<EngineOutput<PdfBasicOutputResult>, EngineError> {
        let args = [
            "pdf".into(),
            "unlock".into(),
            req.pdf.clone().into_os_string(),
            "-o".into(),
            req.salida.clone().into_os_string(),
            "--password-stdin".into(),
        ];
        let input = serde_json::json!({"password":req.password});
        self.run_input(&args, Some(input.to_string().into_bytes()))
    }

    pub fn pdf_redact(
        &self,
        req: &PdfRedactRequest,
    ) -> Result<EngineOutput<PdfRedactResult>, EngineError> {
        let mut args = vec![
            OsString::from("pdf"),
            OsString::from("redact"),
            req.pdf.as_os_str().to_os_string(),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
        ];
        for term in &req.buscar {
            if !term.trim().is_empty() {
                args.push(OsString::from(format!("--buscar={term}")));
            }
        }
        if req.limpiar_meta {
            args.push(OsString::from("--limpiar-meta"));
        }
        self.run_typed(&args)
    }

    pub fn pdf_to_images(
        &self,
        req: &PdfToImagesRequest,
    ) -> Result<EngineOutput<PdfToImagesResult>, EngineError> {
        let args = vec![
            OsString::from("pdf"),
            OsString::from("to-images"),
            req.pdf.as_os_str().to_os_string(),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
            OsString::from(format!("--paginas={}", req.paginas)),
            OsString::from("--formato"),
            OsString::from(req.formato.as_cli_str()),
            OsString::from("--dpi"),
            OsString::from(req.dpi.to_string()),
        ];
        self.run_typed(&args)
    }

    pub fn pdf_from_images(
        &self,
        req: &PdfFromImagesRequest,
    ) -> Result<EngineOutput<PdfFromImagesResult>, EngineError> {
        let mut args = vec![
            OsString::from("pdf"),
            OsString::from("from-images"),
            OsString::from("-o"),
            req.salida.as_os_str().to_os_string(),
        ];
        for img in &req.imagenes {
            args.push(img.as_os_str().to_os_string());
        }
        self.run_typed(&args)
    }

    fn run_typed<T: DeserializeOwned>(
        &self,
        args: &[OsString],
    ) -> Result<EngineOutput<T>, EngineError> {
        self.run_input(args, None)
    }

    fn run_input<T: DeserializeOwned>(
        &self,
        args: &[OsString],
        input: Option<Vec<u8>>,
    ) -> Result<EngineOutput<T>, EngineError> {
        use std::io::Write;
        use std::process::Stdio;
        if !self.python_path.is_file() {
            return Err(EngineError::new(format!(
                "No se encontró el ejecutable de Python en '{}'.",
                self.python_path.display()
            )));
        }
        if !self.engine_path.is_file() {
            return Err(EngineError::new(format!(
                "No se encontró el motor en '{}'.",
                self.engine_path.display()
            )));
        }

        let mut cmd = Command::new(&self.python_path);
        cmd.arg(&self.engine_path)
            .args(args)
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1");

        if let Some(engine_dir) = self.engine_path.parent() {
            cmd.current_dir(engine_dir);
        }

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                EngineError::new(format!(
                    "No se pudo iniciar Python ({}): {e}",
                    self.python_path.display()
                ))
            })?;

        if let Some(data) = input {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(&data);
            }
        }
        let output = child
            .wait_with_output()
            .map_err(|e| EngineError::new(e.to_string()))?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let exit_code = output.status.code();

        if let Some(json_val) = extract_last_json_object(&stdout) {
            let is_ok = json_val
                .get("ok")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !is_ok {
                let err_msg = json_val
                    .get("error")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| {
                        "El motor Python devolvió un error sin detalle.".to_string()
                    });

                return Err(EngineError {
                    message: err_msg,
                    stderr_log: stderr,
                    exit_code,
                });
            }

            if !output.status.success() {
                return Err(EngineError {
                    message: format!(
                        "El proceso Python terminó con código {:?}. {}",
                        exit_code,
                        tail_lines(&stderr, 6)
                    ),
                    stderr_log: stderr,
                    exit_code,
                });
            }

            let parsed = serde_json::from_value::<T>(json_val).map_err(|e| EngineError {
                message: format!("Respuesta JSON inesperada del motor: {e}"),
                stderr_log: stderr.clone(),
                exit_code,
            })?;

            return Ok(EngineOutput {
                data: parsed,
                stderr_log: stderr,
            });
        }

        let detalle = if !stderr.is_empty() {
            tail_lines(&stderr, 10)
        } else if !stdout.trim().is_empty() {
            tail_lines(stdout.trim(), 10)
        } else {
            "Sin salida en stdout ni stderr.".to_string()
        };

        Err(EngineError {
            message: format!(
                "El motor no devolvió una respuesta JSON válida (código {:?}): {}",
                exit_code, detalle
            ),
            stderr_log: stderr,
            exit_code,
        })
    }
}

fn extract_last_json_object(stdout: &str) -> Option<serde_json::Value> {
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                if val.is_object() {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn tail_lines(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect();
    if lines.len() <= max_lines {
        lines.join("\n")
    } else {
        lines[lines.len() - max_lines..].join("\n")
    }
}

/// Abre un archivo o carpeta con su aplicación predeterminada en Windows.
pub fn open_file(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("No existe la ruta: {}", path.display()));
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: cadena UTF-16 terminada en cero y válida durante la llamada.
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                null(),
                name.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if (result as isize) <= 32 {
            return Err(format!("No se pudo abrir {}.", path.display()));
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Err("Apertura automática solo soportada en Windows.".to_string())
    }
}

/// Abre la carpeta contenedora en el Explorador de Windows, seleccionando el archivo si existe.
pub fn open_containing_folder(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if path.is_dir() {
            Command::new("explorer.exe")
                .arg(path)
                .spawn()
                .map_err(|e| format!("No se pudo abrir la carpeta '{}': {e}", path.display()))?;
            return Ok(());
        }

        if path.is_file() {
            Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{}\"", path.display()))
                .spawn()
                .map_err(|e| {
                    format!(
                        "No se pudo abrir el Explorador para '{}': {e}",
                        path.display()
                    )
                })?;
            return Ok(());
        }

        if let Some(parent) = path.parent().filter(|p| p.is_dir()) {
            Command::new("explorer.exe")
                .arg(parent)
                .spawn()
                .map_err(|e| format!("No se pudo abrir la carpeta '{}': {e}", parent.display()))?;
            return Ok(());
        }

        Err(format!(
            "No se encontró la ruta o carpeta: {}",
            path.display()
        ))
    }

    #[cfg(not(windows))]
    {
        let _ = path;
        Err("Explorador solo soportado en Windows.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_last_valid_json_line_ignoring_noise() {
        let out = "Cargando...\n{\"ok\": false, \"error\": \"viejo\"}\nlog suelto\n{\"ok\": true, \"paginas\": 4}\n";
        let val = extract_last_json_object(out).expect("debe extraer la última línea JSON");
        assert_eq!(val.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(val.get("paginas").and_then(|v| v.as_u64()), Some(4));
    }

    #[test]
    fn encrypted_inspect_json_deserializes_with_defaults() {
        let raw = r#"{"ok": true, "archivo": "secreto.pdf", "tamano_bytes": 512, "cifrado": true, "paginas": 0}"#;
        let parsed: PdfInspectResult = serde_json::from_str(raw).expect("debe deserializar");
        assert!(parsed.cifrado);
        assert_eq!(parsed.paginas, 0);
        assert_eq!(parsed.orientacion, "");
    }
}
