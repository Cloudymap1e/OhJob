use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use serde_json::Value;
use std::path::{Path, PathBuf};
use tokio::fs;
use tokio::process::Command;
use tracing::warn;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Pdf,
    Tex,
    Json,
}

impl ExportFormat {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pdf" => Some(Self::Pdf),
            "tex" => Some(Self::Tex),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Tex => "tex",
            Self::Json => "json",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ArtifactResult {
    pub format: ExportFormat,
    pub path: PathBuf,
    pub size_bytes: u64,
}

pub fn render_latex(payload: &Value, lang: &str) -> String {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Candidate");
    let sections = payload
        .get("sections")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut body = String::new();
    for section in sections {
        let title = section
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Section");
        body.push_str(&format!("\\section*{{{}}}\n", latex_escape(title)));
        if let Some(items) = section.get("items").and_then(Value::as_array) {
            body.push_str("\\begin{itemize}\n");
            for item in items {
                let text = if lang == "zh" {
                    item.get("body_zh")
                        .and_then(Value::as_str)
                        .or_else(|| item.get("body_en").and_then(Value::as_str))
                        .unwrap_or("")
                } else {
                    item.get("body_en")
                        .and_then(Value::as_str)
                        .or_else(|| item.get("body_zh").and_then(Value::as_str))
                        .unwrap_or("")
                };
                body.push_str(&format!("\\item {}\n", latex_escape(text)));
            }
            body.push_str("\\end{itemize}\n");
        }
    }

    format!(
        r#"\documentclass[10pt]{{article}}
\usepackage[margin=0.5in]{{geometry}}
\usepackage{{enumitem}}
\usepackage{{xeCJK}}
\setlist[itemize]{{leftmargin=1.2em, itemsep=2pt, topsep=2pt}}
\pagenumbering{{gobble}}
\begin{{document}}
{{\LARGE \textbf{{{name}}}}}\\[6pt]
{body}
\end{{document}}
"#
    )
}

fn latex_escape(input: &str) -> String {
    input
        .replace('\\', "\\textbackslash{}")
        .replace('&', "\\&")
        .replace('%', "\\%")
        .replace('$', "\\$")
        .replace('#', "\\#")
        .replace('_', "\\_")
        .replace('{', "\\{")
        .replace('}', "\\}")
        .replace('~', "\\textasciitilde{}")
        .replace('^', "\\textasciicircum{}")
}

pub async fn export_snapshot(
    snapshot_id: Uuid,
    payload: &Value,
    format: ExportFormat,
    out_dir: &Path,
    tectonic_bin: &str,
) -> Result<ArtifactResult> {
    fs::create_dir_all(out_dir)
        .await
        .with_context(|| format!("failed to create output dir {}", out_dir.display()))?;

    let stamp = Utc::now().format("%Y%m%d%H%M%S");
    let base = format!("resume_{}_{}", snapshot_id, stamp);

    match format {
        ExportFormat::Json => {
            let path = out_dir.join(format!("{}.json", base));
            fs::write(&path, serde_json::to_vec_pretty(payload)?)
                .await
                .with_context(|| format!("failed to write {}", path.display()))?;
            let meta = fs::metadata(&path).await?;
            Ok(ArtifactResult {
                format,
                path,
                size_bytes: meta.len(),
            })
        }
        ExportFormat::Tex => {
            let path = out_dir.join(format!("{}.tex", base));
            let tex = render_latex(payload, "en");
            fs::write(&path, tex)
                .await
                .with_context(|| format!("failed to write {}", path.display()))?;
            let meta = fs::metadata(&path).await?;
            Ok(ArtifactResult {
                format,
                path,
                size_bytes: meta.len(),
            })
        }
        ExportFormat::Pdf => {
            let tex_path = out_dir.join(format!("{}.tex", base));
            let tex = render_latex(payload, "zh");
            fs::write(&tex_path, tex)
                .await
                .with_context(|| format!("failed to write {}", tex_path.display()))?;

            let output = Command::new(tectonic_bin)
                .arg("--outdir")
                .arg(out_dir)
                .arg(&tex_path)
                .output()
                .await;

            match output {
                Ok(out) if out.status.success() => {
                    let pdf_path = out_dir.join(format!("{}.pdf", base));
                    let meta = fs::metadata(&pdf_path)
                        .await
                        .with_context(|| format!("missing compiled pdf {}", pdf_path.display()))?;
                    Ok(ArtifactResult {
                        format,
                        path: pdf_path,
                        size_bytes: meta.len(),
                    })
                }
                Ok(out) => {
                    warn!(stderr = %String::from_utf8_lossy(&out.stderr), "tectonic compile failed");
                    Err(anyhow!("tectonic compile failed"))
                }
                Err(err) => {
                    warn!(error = %err, "failed to execute tectonic");
                    Err(anyhow!("failed to execute tectonic: {err}"))
                }
            }
        }
    }
}

pub async fn compile_latex_pdf(
    snapshot_id: Uuid,
    latex: &str,
    out_dir: &Path,
    tectonic_bin: &str,
) -> Result<ArtifactResult> {
    fs::create_dir_all(out_dir)
        .await
        .with_context(|| format!("failed to create output dir {}", out_dir.display()))?;

    let stamp = Utc::now().format("%Y%m%d%H%M%S");
    let base = format!("resume_preview_{}_{}", snapshot_id, stamp);
    let tex_path = out_dir.join(format!("{}.tex", base));

    fs::write(&tex_path, latex)
        .await
        .with_context(|| format!("failed to write {}", tex_path.display()))?;

    let output = Command::new(tectonic_bin)
        .arg("--outdir")
        .arg(out_dir)
        .arg(&tex_path)
        .output()
        .await;

    match output {
        Ok(out) if out.status.success() => {
            let pdf_path = out_dir.join(format!("{}.pdf", base));
            let meta = fs::metadata(&pdf_path)
                .await
                .with_context(|| format!("missing compiled pdf {}", pdf_path.display()))?;
            Ok(ArtifactResult {
                format: ExportFormat::Pdf,
                path: pdf_path,
                size_bytes: meta.len(),
            })
        }
        Ok(out) => {
            warn!(stderr = %String::from_utf8_lossy(&out.stderr), "tectonic compile failed");
            Err(anyhow!("tectonic compile failed"))
        }
        Err(err) => {
            warn!(error = %err, "failed to execute tectonic");
            Err(anyhow!("failed to execute tectonic: {err}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn renders_tex_output() {
        let payload = serde_json::json!({
            "name": "Alex Morgan",
            "sections": [
                {
                    "title": "Experience",
                    "items": [
                        {"body_en": "Built backend systems", "body_zh": "构建后端系统"}
                    ]
                }
            ]
        });

        let dir = std::env::temp_dir().join(format!("exporter_test_{}", Uuid::new_v4()));
        let artifact = export_snapshot(
            Uuid::new_v4(),
            &payload,
            ExportFormat::Tex,
            &dir,
            "tectonic",
        )
        .await
        .unwrap();
        assert_eq!(artifact.format, ExportFormat::Tex);
        assert!(artifact.size_bytes > 0);
    }

    #[tokio::test]
    async fn pdf_export_fails_gracefully_without_tectonic() {
        let payload = serde_json::json!({"name": "Alex", "sections": []});
        let dir = std::env::temp_dir().join(format!("exporter_test_{}", Uuid::new_v4()));
        let result = export_snapshot(
            Uuid::new_v4(),
            &payload,
            ExportFormat::Pdf,
            &dir,
            "tectonic-does-not-exist",
        )
        .await;

        assert!(result.is_err());
    }
}
