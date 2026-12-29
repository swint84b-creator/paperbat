use crate::edit_in_place::page_rotation;
use crate::page::displayed_size;
use crate::{PdfError, Result};
use lopdf::{Document, Object};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageInfo {
    pub page_number: u32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub rotation: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfMetadata {
    pub file_name: String,
    pub file_path: String,
    pub file_size_bytes: u64,
    pub pdf_version: String,
    pub page_count: u32,
    pub encrypted: bool,
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub creator: Option<String>,
    pub pages: Vec<PageInfo>,
}

fn read_info_string(doc: &Document, info_dict: &lopdf::Dictionary, key: &[u8]) -> Option<String> {
    let obj = info_dict.get(key).ok()?;
    let resolved = match obj {
        Object::Reference(id) => doc.get_object(*id).ok()?,
        other => other,
    };
    match resolved {
        Object::String(bytes, _) => {
            if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
                let u16s: Vec<u16> = bytes[2..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                Some(String::from_utf16_lossy(&u16s).trim().to_string())
            } else {
                let s = String::from_utf8_lossy(bytes).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            }
        }
        _ => None,
    }
}

pub fn requires_password(path: &Path) -> Result<bool> {
    let doc = match crate::load::document(path) {
        Ok(d) => d,
        Err(lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_)) => return Ok(true),
        Err(e) => return Err(PdfError::Lopdf(e)),
    };
    if !doc.is_encrypted() {
        return Ok(false);
    }
    let mut probe = doc;
    Ok(probe.decrypt("").is_err())
}

fn inspect_loaded_doc(path: &Path, meta: &std::fs::Metadata, doc: &Document) -> PdfMetadata {
    let encrypted = doc.is_encrypted();
    let (title, author, subject, creator) = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .and_then(|id| doc.get_object(id).ok())
        .and_then(|o| o.as_dict().ok())
        .map(|dict| {
            (
                read_info_string(doc, dict, b"Title"),
                read_info_string(doc, dict, b"Author"),
                read_info_string(doc, dict, b"Subject"),
                read_info_string(doc, dict, b"Creator"),
            )
        })
        .unwrap_or((None, None, None, None));

    let page_map = doc.get_pages();
    let mut pages = Vec::with_capacity(page_map.len());
    for (page_num, page_id) in page_map {
        let (eff_w, eff_h) = displayed_size(doc, page_id);
        let rot = i64::from(page_rotation(doc, page_id));
        pages.push(PageInfo {
            page_number: page_num,
            width_pt: eff_w,
            height_pt: eff_h,
            rotation: rot,
        });
    }

    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "document.pdf".to_string());

    PdfMetadata {
        file_name,
        file_path: path.to_string_lossy().to_string(),
        file_size_bytes: meta.len(),
        pdf_version: doc.version.clone(),
        page_count: pages.len() as u32,
        encrypted,
        title,
        author,
        subject,
        creator,
        pages,
    }
}

pub fn inspect_pdf(path: &Path) -> Result<PdfMetadata> {
    let meta = std::fs::metadata(path)?;
    let doc = match crate::load::document(path) {
        Ok(d) => d,
        Err(lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_)) => {
            return Err(PdfError::PasswordRequired);
        }
        Err(e) => return Err(PdfError::Lopdf(e)),
    };
    Ok(inspect_loaded_doc(path, &meta, &doc))
}

pub fn inspect_pdf_unlocked(path: &Path) -> Result<PdfMetadata> {
    let meta = std::fs::metadata(path)?;
    let mut doc = match crate::load::document(path) {
        Ok(d) => d,
        Err(lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_)) => {
            return Err(PdfError::PasswordRequired);
        }
        Err(e) => return Err(PdfError::Lopdf(e)),
    };
    if doc.is_encrypted() && doc.decrypt("").is_err() {
        return Err(PdfError::PasswordRequired);
    }
    Ok(inspect_loaded_doc(path, &meta, &doc))
}

pub fn extract_text(path: &Path, pages: Option<&[u32]>) -> Result<String> {
    let doc = crate::load::document(path)?;
    let page_map = doc.get_pages();
    let total = page_map.len() as u32;
    let selected: Vec<u32> = match pages {
        Some(list) if !list.is_empty() => {
            for &p in list {
                if p == 0 || p > total {
                    return Err(PdfError::PageOutOfRange { page: p, total });
                }
            }
            list.to_vec()
        }
        _ => (1..=total).collect(),
    };
    let mut pages_text = Vec::new();
    for p in &selected {
        let positioned = page_map
            .get(p)
            .map(|id| crate::layout::extract_page_text(&doc, *id))
            .unwrap_or_default();
        if positioned.trim().is_empty() {
            // Fall back to stream-order extraction (e.g. text inside form
            // XObjects) with RTL repair applied per line.
            let raw = doc.extract_text(&[*p]).unwrap_or_default();
            pages_text.push(crate::rtl::fix_rtl_text(&raw));
        } else {
            pages_text.push(positioned);
        }
    }
    Ok(pages_text.join("\n"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub page_number: u32,
    pub snippet: String,
    pub match_count: usize,
    /// Position of every match; only filled in by [`locate_text`]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matches: Vec<SearchMatch>,
}

/// One place where the searched words stand.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchMatch {
    /// Usually one box, more when the match runs over the end of a line
    pub rects: Vec<crate::NormalizedRect>,
    pub snippet: String,
}

/// Pages that contain `query`, ignoring case.
pub fn search_text(path: &Path, query: &str) -> Result<Vec<SearchHit>> {
    search_pages(path, query, false)
}

/// As [`search_text`], with the position of every match for highlighting.
pub fn locate_text(path: &Path, query: &str) -> Result<Vec<SearchHit>> {
    search_pages(path, query, true)
}

fn search_pages(path: &Path, query: &str, locate: bool) -> Result<Vec<SearchHit>> {
    let (q, _) = crate::rtl::normalize_for_rtl_search(query.trim());
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let doc = crate::load::document(path)?;
    let page_map = doc.get_pages();
    let total = page_map.len() as u32;
    let mut hits = Vec::new();
    for p in 1..=total {
        let positioned = page_map
            .get(&p)
            .map(|id| crate::layout::extract_page_text(&doc, *id))
            .unwrap_or_default();
        let page_text = if positioned.trim().is_empty() {
            match doc.extract_text(&[p]) {
                Ok(raw) => crate::rtl::fix_rtl_text(&raw),
                Err(_) => continue,
            }
        } else {
            positioned
        };
        let (lower, byte_map) = crate::rtl::normalize_for_rtl_search(&page_text);
        // Words may stand on either side of the end of a line
        let lower = lower.replace('\n', " ");
        let count = lower.matches(&q).count();
        if count > 0 {
            let match_start = lower.find(&q).unwrap_or(0);
            let match_end = (match_start + q.len()).min(lower.len());
            let orig_match_start = byte_map.get(match_start).copied().unwrap_or(0);
            let orig_match_end = byte_map.get(match_end).copied().unwrap_or(page_text.len());
            let start = page_text.floor_char_boundary(orig_match_start.saturating_sub(45));
            let end = page_text.ceil_char_boundary((orig_match_end + 65).min(page_text.len()));
            let snippet = page_text[start..end].replace(['\r', '\n'], " ");
            let matches = match page_map.get(&p) {
                Some(id) if locate => crate::locate::locate_on_page(&doc, *id, p, &q),
                _ => Vec::new(),
            };
            hits.push(SearchHit {
                page_number: p,
                snippet,
                match_count: count.max(matches.len()),
                matches,
            });
        }
    }
    Ok(hits)
}

pub fn unlock_pdf(input: &Path, password: &str, output: &Path) -> Result<()> {
    let mut doc = Document::load_mem_with_options(
        &crate::load::read(input)?,
        lopdf::LoadOptions::with_password(password),
    )?;
    if doc.is_encrypted() {
        doc.decrypt(password)?;
    }
    doc.encryption_state = None;
    crate::save_doc_atomic(&mut doc, output)?;
    Ok(())
}
