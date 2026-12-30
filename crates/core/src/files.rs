use crate::OfficeStatus;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Capabilities {
    pub python_version: String,
    pub modulos: BTreeMap<String, bool>,
    pub office: OfficeStatus,
    pub tesseract: Option<PathBuf>,
    pub pandoc: Option<PathBuf>,
    pub languages: Vec<String>,
    pub conversions: BTreeMap<String, Vec<String>>,
    pub pdf_tools: Vec<String>,
}

impl Capabilities {
    pub fn supports(&self, source: &str, target: &str) -> bool {
        self.conversions
            .get(source)
            .is_some_and(|list| list.iter().any(|t| t == target))
    }

    pub fn common_targets<'a>(&'a self, files: &[FileInfo]) -> Vec<&'a str> {
        let Some(first) = files.first() else {
            return vec![];
        };
        self.conversions
            .get(&first.format)
            .into_iter()
            .flatten()
            .filter(|target| files.iter().all(|f| self.supports(&f.format, target)))
            .map(String::as_str)
            .collect()
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct FileInfo {
    pub path: PathBuf,
    pub format: String,
    pub bytes: u64,
    pub pages: Option<u32>,
    pub sheets: Vec<String>,
    pub encrypted: bool,
    pub recommended: String,
    pub error: String,
    #[serde(skip)]
    pub range: String,
}

pub fn collect_files(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    let mut todo: Vec<_> = paths.into_iter().rev().collect();
    let mut files = Vec::new();
    while let Some(path) = todo.pop() {
        if path.is_dir() {
            let mut children = Vec::new();
            for entry in fs::read_dir(&path)
                .map_err(|e| format!("No se pudo leer {}. {e}", path.display()))?
            {
                let entry = entry.map_err(|e| e.to_string())?;
                let ty = entry.file_type().map_err(|e| e.to_string())?;
                if ty.is_symlink() || entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                if ty.is_dir() || ty.is_file() {
                    children.push(entry.path());
                }
            }
            children.sort();
            todo.extend(children.into_iter().rev());
        } else if let Some(ext) = path.extension() {
            if matches!(
                ext.to_string_lossy().to_ascii_lowercase().as_str(),
                "pdf"
                    | "docx"
                    | "doc"
                    | "ppt"
                    | "pptx"
                    | "odp"
                    | "odt"
                    | "rtf"
                    | "xls"
                    | "xlsx"
                    | "ods"
                    | "txt"
                    | "html"
                    | "htm"
                    | "md"
                    | "markdown"
                    | "csv"
                    | "tsv"
                    | "json"
                    | "png"
                    | "jpg"
                    | "jpeg"
                    | "bmp"
                    | "tif"
                    | "tiff"
                    | "webp"
            ) {
                files.push(path);
            }
        }
    }
    if files.is_empty() {
        Err("No se encontraron documentos compatibles.".into())
    } else {
        Ok(files)
    }
}

/// Índices de página para validar la selección antes de encolar.
pub fn pages(spec: &str, total: u32) -> Result<Vec<u32>, String> {
    let mut selected = Vec::new();
    let spec = spec.trim();
    if spec.is_empty() || spec.eq_ignore_ascii_case("all") {
        return Ok((1..=total).collect());
    }
    for part in spec.split(',') {
        let part = part.trim();
        let invalid = || format!("Rango «{part}» no válido para {total} páginas.");
        let parse = |v: &str| {
            v.trim()
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=total).contains(n))
                .ok_or_else(invalid)
        };
        if let Some((start, end)) = part.split_once('-') {
            if part == "-" {
                return Err(invalid());
            }
            let start = if start.is_empty() { 1 } else { parse(start)? };
            let end = if end.is_empty() { total } else { parse(end)? };
            if start <= end {
                selected.extend(start..=end);
            } else {
                selected.extend((end..=start).rev());
            }
        } else {
            selected.push(parse(part)?);
        }
    }
    Ok(selected)
}

/// Propuesta para la interfaz. El motor vuelve a comprobar al publicar sin reemplazo.
pub fn suggested_output(input: &Path, dir: Option<&Path>, extension: &str) -> PathBuf {
    let folder = dir.or(input.parent()).unwrap_or(Path::new("."));
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let mut path = folder.join(format!("{stem}_conv.{extension}"));
    let mut i = 2;
    while path.exists() {
        path = folder.join(format!("{stem}_conv_{i}.{extension}"));
        i += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_in_order() {
        assert_eq!(pages("3-1, 5,7-", 8).unwrap(), [3, 2, 1, 5, 7, 8]);
        for bad in ["0", "-", "1,,2", "1-4", "3x"] {
            assert!(pages(bad, 3).is_err());
        }
    }

    #[test]
    fn collision_and_recursive_input() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        let src = sub.join("a.pdf");
        fs::write(&src, "src").unwrap();
        let first = suggested_output(&src, None, "pdf");
        fs::write(&first, "first").unwrap();
        assert_eq!(
            suggested_output(&src, None, "pdf"),
            sub.join("a_conv_2.pdf")
        );
        assert_eq!(
            suggested_output(&src, Some(dir.path()), "pdf"),
            dir.path().join("a_conv.pdf")
        );
        assert_eq!(
            collect_files(vec![dir.path().to_owned()]).unwrap(),
            [src, first]
        );
    }

    #[test]
    fn only_shared_targets() {
        let caps: Capabilities = serde_json::from_str(r#"{"python_version":"3.12","modulos":{},"office":{},"languages":[],"pdf_tools":[],"conversions":{"pdf":["txt","docx"],"docx":["txt"]}}"#).unwrap();
        let files = ["pdf", "docx"].map(|s| FileInfo {
            format: s.into(),
            ..Default::default()
        });
        assert_eq!(caps.common_targets(&files), ["txt"]);
        assert!(!caps.supports("png", "ocr"));
    }
}
