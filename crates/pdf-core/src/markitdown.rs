//! Office, web and e-book files to Markdown through Microsoft's MarkItDown, an optional Python
//! tool (`pip install "markitdown[docx,pptx,xlsx,xls,pdf,outlook]"`).
//!
//! Only document types that MarkItDown converts on this computer are accepted. Audio, video links
//! and web addresses are refused, because MarkItDown would send those to online services.

use crate::{PdfError, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// File types that convert without going online.
pub const MARKITDOWN_EXTENSIONS: &[&str] = &[
    "pdf", "docx", "pptx", "xlsx", "xls", "csv", "html", "htm", "epub", "ipynb", "msg", "json",
    "xml",
];

const INSTALL_HINT: &str = "MarkItDown is not installed. Install Python, then run: \
     pip install \"markitdown[docx,pptx,xlsx,xls,pdf,outlook]\"";

fn command(launcher: &[String]) -> Command {
    let mut cmd = Command::new(&launcher[0]);
    cmd.args(&launcher[1..]);
    // Keep accents intact when Windows uses an older code page
    cmd.env("PYTHONUTF8", "1");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// The command that starts MarkItDown, or `None` if it isn't installed. `PAPERBAT_MARKITDOWN`
/// can name the program when it isn't on the PATH.
pub fn find_markitdown() -> Option<Vec<String>> {
    let mut candidates: Vec<Vec<String>> = Vec::new();
    if let Ok(path) = std::env::var("PAPERBAT_MARKITDOWN")
        && !path.is_empty()
    {
        candidates.push(vec![path]);
    }
    candidates.push(vec!["markitdown".into()]);
    for python in ["py", "python3", "python"] {
        candidates.push(vec![python.into(), "-m".into(), "markitdown".into()]);
    }
    candidates.into_iter().find(|launcher| {
        command(launcher)
            .arg("--version")
            .output()
            .is_ok_and(|out| out.status.success())
    })
}

/// Convert a document to Markdown. Returns the number of characters written.
pub fn document_to_markdown(input: &Path, output: &Path) -> Result<usize> {
    let ext = input
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !MARKITDOWN_EXTENSIONS.contains(&ext.as_str()) {
        return Err(PdfError::InvalidInput(format!(
            "Can't convert .{ext} files. Supported: {}",
            MARKITDOWN_EXTENSIONS.join(", ")
        )));
    }
    // An absolute path can't be mistaken for an option or a web address
    let input: PathBuf = std::path::absolute(input)?;
    if !input.is_file() {
        return Err(PdfError::InvalidInput(format!(
            "File not found: {}",
            input.display()
        )));
    }
    let launcher = find_markitdown().ok_or_else(|| PdfError::InvalidInput(INSTALL_HINT.into()))?;
    let out = command(&launcher).arg(&input).output()?;
    if !out.status.success() {
        let log = String::from_utf8_lossy(&out.stderr);
        let reason = log
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("unknown error");
        return Err(PdfError::InvalidInput(format!(
            "MarkItDown failed: {reason}"
        )));
    }
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let text = text.trim();
    if text.is_empty() {
        return Err(PdfError::InvalidInput(
            "No text found. If this is a scan, run OCR on it first.".into(),
        ));
    }
    crate::write_atomic(output, |file| {
        Ok(std::io::Write::write_all(
            file,
            format!("{text}\n").as_bytes(),
        )?)
    })?;
    Ok(text.chars().count())
}
