//! Hands the open PDF to a Claude page in the browser. A web page can't take a file from another
//! program, so the file goes on the clipboard and the user pastes it there.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct ClaudeHandOff {
    /// The PDF is on the clipboard, ready to paste.
    pub copied: bool,
}

/// Accept only a page made in Claude, without anything after its address.
fn claude_page_url(raw: &str) -> Result<String, String> {
    const WRONG: &str = "Use the link of your Claude page. It starts with https://claude.ai/";
    let mut url = url::Url::parse(raw.trim()).map_err(|_| WRONG.to_string())?;
    let page = ["/artifact/", "/code/artifact/", "/public/artifacts/"]
        .iter()
        .any(|start| {
            url.path()
                .strip_prefix(start)
                .is_some_and(|id| !id.is_empty())
        });
    if url.scheme() != "https"
        || url.host_str() != Some("claude.ai")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !page
    {
        return Err(WRONG.to_string());
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.into())
}

/// Name shown on the Claude page: the user's own file name, safe on every system.
fn share_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = base
        .strip_suffix(".pdf")
        .or_else(|| base.strip_suffix(".PDF"))
        .unwrap_or(base);
    let clean: String = stem
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let clean = clean.trim().trim_end_matches('.');
    format!("{}.pdf", if clean.is_empty() { "document" } else { clean })
}

/// Copy the current state of the document, unsaved edits included, under its own name. The
/// previous copy is removed first, so only one is ever left behind.
fn share_copy(source: &Path, name: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("paperbat-claude");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(share_name(name));
    std::fs::copy(source, &target).map_err(|e| format!("Could not copy the PDF: {e}"))?;
    Ok(target)
}

#[cfg(windows)]
fn copy_file_to_clipboard(path: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // The path travels in a variable, so no character in it can be read as a command
    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-Command",
            "$ErrorActionPreference = 'Stop'; Set-Clipboard -LiteralPath $env:PAPERBAT_SHARE_FILE",
        ])
        .env("PAPERBAT_SHARE_FILE", path)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "macos")]
fn copy_file_to_clipboard(path: &Path) -> bool {
    std::process::Command::new("osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "set the clipboard to (POSIX file (item 1 of argv))",
            "-e",
            "end run",
        ])
        .arg(path)
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn copy_file_to_clipboard(_path: &Path) -> bool {
    false
}

/// Put the PDF on the clipboard and open the user's Claude page in the browser.
#[tauri::command]
pub async fn cmd_send_to_claude(
    path: String,
    name: String,
    url: String,
) -> Result<ClaudeHandOff, String> {
    let url = claude_page_url(&url)?;
    tauri::async_runtime::spawn_blocking(move || {
        let shared = share_copy(Path::new(&path), &name)?;
        let copied = copy_file_to_clipboard(&shared);
        crate::updater::open_in_browser(&url)?;
        Ok(ClaudeHandOff { copied })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Check a link before it is remembered. Returns it without query or fragment.
#[tauri::command]
pub fn cmd_check_claude_link(url: String) -> Result<String, String> {
    claude_page_url(&url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_claude_pages_are_accepted() {
        assert_eq!(
            claude_page_url(" https://claude.ai/code/artifact/ab-12?x=1#top ").unwrap(),
            "https://claude.ai/code/artifact/ab-12"
        );
        assert!(claude_page_url("https://claude.ai/artifact/4MD").is_ok());
        for bad in [
            "",
            "claude.ai/artifact/x",
            "http://claude.ai/artifact/x",
            "https://claude.ai/",
            "https://claude.ai/artifact/",
            "https://claude.ai.evil.com/artifact/x",
            "https://claude.ai@evil.com/artifact/x",
            "https://claude.ai:8443/artifact/x",
            "file:///C:/Windows/System32/calc.exe",
        ] {
            assert!(claude_page_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn shared_copy_keeps_the_document_name() {
        assert_eq!(share_name("Facture été.pdf"), "Facture été.pdf");
        assert_eq!(share_name("..\\a:b?.PDF"), "a_b_.pdf");
        assert_eq!(share_name(".pdf"), "document.pdf");
        assert_eq!(share_name(".."), "document.pdf");
    }
}
