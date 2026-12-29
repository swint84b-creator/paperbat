use crate::icons::*;
use crate::tauri_api;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy)]
pub struct ToolDef {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub color: &'static str,
    pub keywords: &'static [&'static str],
    pub icon: &'static str,
}

#[derive(Clone, Copy)]
pub struct ToolCategory {
    pub id: &'static str,
    pub title: &'static str,
    pub tools: &'static [ToolDef],
}

pub const PINNED_TOOLS_KEY: &str = "paperbat.home.pinned_tools.v1";
pub const HOME_PREFS_KEY: &str = "paperbat.home.prefs.v1";

pub const DEFAULT_PINNED_TOOLS: &[&str] = &[
    "combine",
    "compress",
    "export_docx",
    "sign",
    "organize",
    "protect",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomePrefs {
    #[serde(default = "default_true")]
    pub show_hero: bool,
    #[serde(default = "default_true")]
    pub show_tools: bool,
    #[serde(default = "default_true")]
    pub show_templates: bool,
    #[serde(default = "default_true")]
    pub show_for_you: bool,
    #[serde(default = "default_recent_view")]
    pub recent_view: String,
    #[serde(default = "default_true")]
    pub restore_session: bool,
    #[serde(default = "default_zoom_mode")]
    pub default_zoom_mode: String,
    #[serde(default = "default_print_dpi")]
    pub default_print_dpi: u32,
    #[serde(default)]
    pub default_print_margin_mm: u32,
}

fn default_true() -> bool {
    true
}

fn default_recent_view() -> String {
    "list".to_string()
}

fn default_zoom_mode() -> String {
    "fit_width".to_string()
}

fn default_print_dpi() -> u32 {
    200
}

impl Default for HomePrefs {
    fn default() -> Self {
        Self {
            show_hero: true,
            show_tools: true,
            show_templates: true,
            show_for_you: true,
            recent_view: default_recent_view(),
            restore_session: true,
            default_zoom_mode: default_zoom_mode(),
            default_print_dpi: default_print_dpi(),
            default_print_margin_mm: 0,
        }
    }
}

pub fn load_home_prefs() -> HomePrefs {
    tauri_api::storage_get(HOME_PREFS_KEY)
        .and_then(|raw| serde_json::from_str::<HomePrefs>(&raw).ok())
        .map(|mut p| {
            if p.recent_view != "grid" {
                p.recent_view = "list".to_string();
            }
            if !matches!(
                p.default_zoom_mode.as_str(),
                "fit_width" | "fit_page" | "actual"
            ) {
                p.default_zoom_mode = "fit_width".to_string();
            }
            if !matches!(p.default_print_dpi, 200 | 300 | 400 | 600) {
                p.default_print_dpi = 200;
            }
            if !matches!(p.default_print_margin_mm, 0 | 6 | 12) {
                p.default_print_margin_mm = 0;
            }
            p
        })
        .unwrap_or_default()
}

pub fn save_home_prefs(prefs: &HomePrefs) {
    if let Ok(json) = serde_json::to_string(prefs) {
        tauri_api::storage_set(HOME_PREFS_KEY, &json);
    }
}

pub fn default_pinned_vec() -> Vec<String> {
    DEFAULT_PINNED_TOOLS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

pub fn load_pinned_tools() -> Vec<String> {
    let Some(raw) = tauri_api::storage_get(PINNED_TOOLS_KEY) else {
        return default_pinned_vec();
    };
    let Ok(parsed) = serde_json::from_str::<Vec<String>>(&raw) else {
        return default_pinned_vec();
    };
    let mut clean = Vec::new();
    for id in parsed {
        if find_tool(&id).is_some() && !clean.iter().any(|existing| existing == &id) {
            clean.push(id);
        }
    }
    clean
}

pub fn save_pinned_tools(ids: &[String]) {
    if let Ok(json) = serde_json::to_string(ids) {
        tauri_api::storage_set(PINNED_TOOLS_KEY, &json);
    }
}

pub fn is_default_pinned(ids: &[String]) -> bool {
    ids.len() == DEFAULT_PINNED_TOOLS.len()
        && ids
            .iter()
            .zip(DEFAULT_PINNED_TOOLS.iter())
            .all(|(a, b)| a == b)
}

pub fn find_tool(id: &str) -> Option<ToolDef> {
    all_tools_flat().find(|t| t.id == id)
}

/// Total number of tools in the registry, so counts shown in the UI cannot drift.
pub fn tool_count() -> usize {
    all_tools_flat().count()
}

pub fn all_tools_flat() -> impl Iterator<Item = ToolDef> {
    ALL_TOOLS_CATEGORIES
        .iter()
        .flat_map(|cat| cat.tools.iter().copied())
}

pub const ALL_TOOLS_CATEGORIES: &[ToolCategory] = &[
    ToolCategory {
        id: "create",
        title: "Create",
        tools: &[
            ToolDef {
                id: "word_to_pdf",
                label: "Word to PDF (.docx)",
                description: "Convert a Word document into a PDF with headings, lists, tables, and images.",
                color: "#2563eb",
                keywords: &["word", "docx", "convert", "create", "document"],
                icon: IC_FILE,
            },
            ToolDef {
                id: "md_to_pdf",
                label: "Markdown to PDF",
                description: "Turn a Markdown file into a PDF with selectable text.",
                color: "#22c55e",
                keywords: &["markdown", "md", "create", "convert", "notes"],
                icon: IC_FILE,
            },
            ToolDef {
                id: "images_to_pdf",
                label: "Images to PDF",
                description: "Bundle multiple PNG or JPEG photos into a single clean PDF.",
                color: "#8b5cf6",
                keywords: &["create", "images", "photos", "scan", "convert"],
                icon: IC_UPLOAD,
            },
            ToolDef {
                id: "scan_to_pdf",
                label: "Create PDF from Scan",
                description: "Acquire pages from a local Windows WIA or Linux SANE scanner directly into a new PDF.",
                color: "#06b6d4",
                keywords: &[
                    "scan", "scanner", "wia", "sane", "capture", "create", "paper",
                ],
                icon: IC_SCANNER,
            },
            ToolDef {
                id: "create_template",
                label: "Create from Template",
                description: "Generate Invoice, Resume, Meeting Notes, Event Flyer, Cover Letter, Proposal, Mutual NDA, or Certificate PDFs.",
                color: "#ec4899",
                keywords: &[
                    "template",
                    "invoice",
                    "resume",
                    "flyer",
                    "meeting",
                    "proposal",
                    "cover letter",
                    "nda",
                    "contract",
                    "certificate",
                ],
                icon: IC_GRID,
            },
            ToolDef {
                id: "ocr",
                label: "Recognize Text (Offline OCR)",
                description: "Turn scanned PDFs into searchable, selectable documents using Tesseract or native Windows OCR.",
                color: "#0ea5e9",
                keywords: &[
                    "ocr",
                    "scan",
                    "recognize",
                    "searchable",
                    "tesseract",
                    "text",
                    "offline",
                ],
                icon: IC_SEARCH,
            },
        ],
    },
    ToolCategory {
        id: "export",
        title: "Export",
        tools: &[
            ToolDef {
                id: "export_docx",
                label: "Export to Word (.docx)",
                description: "Convert PDF content into an editable Microsoft Word document.",
                color: "#2563eb",
                keywords: &["word", "docx", "convert", "export", "document"],
                icon: IC_FILE,
            },
            ToolDef {
                id: "export_md",
                label: "Export to Markdown (.md)",
                description: "Extract structured Markdown text ready for docs and notes.",
                color: "#10b981",
                keywords: &["markdown", "md", "notes", "obsidian", "export"],
                icon: IC_EXPORT,
            },
            ToolDef {
                id: "doc_to_md",
                label: "Any Document to Markdown",
                description: "Convert Word, PowerPoint, Excel, HTML or EPUB files with MarkItDown.",
                color: "#0ea5e9",
                keywords: &["markitdown", "markdown", "md", "word", "excel", "powerpoint", "epub"],
                icon: IC_EXPORT,
            },
            ToolDef {
                id: "export_html",
                label: "Export to HTML",
                description: "Export clean web-ready HTML with preserved document structure.",
                color: "#f97316",
                keywords: &["html", "web", "browser", "export"],
                icon: IC_GLOBE,
            },
            ToolDef {
                id: "text",
                label: "Extract All Text",
                description: "Pull clean plain text from every page for copying or analysis.",
                color: "#60a5fa",
                keywords: &["extract", "text", "plain", "copy", "ocr"],
                icon: IC_LIST,
            },
            ToolDef {
                id: "export_images",
                label: "Export to PNG / JPEG",
                description: "Render every PDF page as crisp high-DPI PNG or JPEG images.",
                color: "#f43f5e",
                keywords: &["png", "jpeg", "jpg", "image", "render", "raster"],
                icon: IC_IMAGE,
            },
        ],
    },
    ToolCategory {
        id: "edit",
        title: "Edit & Annotate",
        tools: &[
            ToolDef {
                id: "edit",
                label: "Edit PDF",
                description: "Edit existing text and images in-place directly on the page.",
                color: "#38bdf8",
                keywords: &["edit", "text", "image", "in-place", "replace", "modify"],
                icon: IC_EDIT,
            },
            ToolDef {
                id: "add_text",
                label: "Add Text Box",
                description: "Insert crisp custom text blocks anywhere on any page.",
                color: "#60a5fa",
                keywords: &["type", "text", "box", "label", "write"],
                icon: IC_TYPE,
            },
            ToolDef {
                id: "insert_image",
                label: "Insert Image",
                description: "Embed PNG or JPEG graphics and logos onto any PDF page.",
                color: "#a78bfa",
                keywords: &["image", "photo", "logo", "picture", "png", "jpeg"],
                icon: IC_IMAGE,
            },
            ToolDef {
                id: "forms",
                label: "Fill PDF Forms",
                description: "Inspect and fill interactive AcroForm fields and checkboxes.",
                color: "#3b82f6",
                keywords: &["form", "acroform", "fields", "fill", "checkbox"],
                icon: IC_CLIPBOARD,
            },
            ToolDef {
                id: "comment",
                label: "Sticky Note Comment",
                description: "Pin review comments and feedback notes to exact coordinates.",
                color: "#f59e0b",
                keywords: &["note", "sticky", "comment", "review", "annotation"],
                icon: IC_COMMENT,
            },
            ToolDef {
                id: "highlight",
                label: "Highlight",
                description: "Draw translucent marker highlights over important passages.",
                color: "#eab308",
                keywords: &["highlight", "marker", "yellow", "annotate"],
                icon: IC_HIGHLIGHT,
            },
            ToolDef {
                id: "draw",
                label: "Freehand Ink Draw",
                description: "Sketch smooth vector ink annotations with custom colors.",
                color: "#fb7185",
                keywords: &["draw", "ink", "pen", "freehand", "sketch"],
                icon: IC_PEN,
            },
            ToolDef {
                id: "stamp",
                label: "Add Stamp",
                description: "Place APPROVED, CONFIDENTIAL, DRAFT, or PAID visual stamps.",
                color: "#ef4444",
                keywords: &["stamp", "approved", "confidential", "draft", "paid"],
                icon: IC_STAMP,
            },
            ToolDef {
                id: "watermark",
                label: "Add Watermark",
                description: "Apply tiled or centered diagonal text watermarks across pages.",
                color: "#22d3ee",
                keywords: &["watermark", "branding", "diagonal", "opacity"],
                icon: IC_DROPLET,
            },
        ],
    },
    ToolCategory {
        id: "organize",
        title: "Organize Pages",
        tools: &[
            ToolDef {
                id: "organize",
                label: "Organize Pages Grid",
                description: "Visually reorder, rotate, duplicate, or delete pages in a grid.",
                color: "#38bdf8",
                keywords: &["organize", "reorder", "rotate", "delete", "grid", "pages"],
                icon: IC_GRID,
            },
            ToolDef {
                id: "combine",
                label: "Combine Files (Merge)",
                description: "Merge two or more PDFs into one unified document.",
                color: "#fb7185",
                keywords: &["merge", "combine", "join", "bind", "append"],
                icon: IC_LAYERS,
            },
            ToolDef {
                id: "insert_blank",
                label: "Insert Blank Page",
                description: "Add a fresh blank sheet after any page in your document.",
                color: "#6366f1",
                keywords: &["blank", "insert", "add page", "new page"],
                icon: IC_PLUS,
            },
            ToolDef {
                id: "insert_from_file",
                label: "Insert Pages from File",
                description: "Insert pages from another PDF, Word (.docx), or image after the current page.",
                color: "#818cf8",
                keywords: &[
                    "insert",
                    "append",
                    "file",
                    "pdf",
                    "docx",
                    "image",
                    "add pages",
                ],
                icon: IC_FILE_PLUS,
            },
            ToolDef {
                id: "split",
                label: "Split / Extract Pages",
                description: "Pull specific page ranges out into a new standalone PDF.",
                color: "#0ea5e9",
                keywords: &["split", "extract", "range", "separate"],
                icon: IC_SCISSORS,
            },
            ToolDef {
                id: "burst",
                label: "Burst Into Chunks",
                description: "Automatically split a large PDF into equal multi-page chunks.",
                color: "#14b8a6",
                keywords: &["burst", "chunk", "batch", "divide"],
                icon: IC_COPY,
            },
            ToolDef {
                id: "crop",
                label: "Crop Pages",
                description: "Trim excess whitespace and adjust page margins cleanly.",
                color: "#84cc16",
                keywords: &["crop", "trim", "margin", "resize"],
                icon: IC_CROP,
            },
            ToolDef {
                id: "compress",
                label: "Compress PDF",
                description: "Reduce file size, with sharp text for scanned pages.",
                color: "#f97316",
                keywords: &["compress", "shrink", "optimize", "size", "reduce", "scan"],
                icon: IC_COMPRESS,
            },
            ToolDef {
                id: "bates",
                label: "Headers / Footers & Bates",
                description: "Stamp page numbers, custom headers, footers, or legal Bates IDs.",
                color: "#a855f7",
                keywords: &["header", "footer", "bates", "numbering", "legal"],
                icon: IC_HASH,
            },
        ],
    },
    ToolCategory {
        id: "sign_secure",
        title: "Sign & Secure",
        tools: &[
            ToolDef {
                id: "sign",
                label: "Fill & Sign",
                description: "Draw it, type it, or lift it from an image, then place it anywhere.",
                color: "#a78bfa",
                keywords: &[
                    "sign",
                    "signature",
                    "draw",
                    "type",
                    "autograph",
                    "photo",
                    "image",
                ],
                icon: IC_PEN,
            },
            ToolDef {
                id: "cert_sign",
                label: "Sign with Certificate",
                description: "Add a digital signature with a .p12 / .pfx ID that shows any later change.",
                color: "#22c55e",
                keywords: &[
                    "certificate",
                    "digital",
                    "signature",
                    "pfx",
                    "p12",
                    "sign",
                    "pki",
                ],
                icon: IC_SHIELD,
            },
            ToolDef {
                id: "protect",
                label: "Protect PDF (AES-256)",
                description: "Encrypt your PDF with AES-256 password protection.",
                color: "#22c55e",
                keywords: &["protect", "encrypt", "password", "aes", "lock", "security"],
                icon: IC_LOCK,
            },
            ToolDef {
                id: "unlock",
                label: "Unlock PDF",
                description: "Remove password protection from a PDF you have access to.",
                color: "#eab308",
                keywords: &["unlock", "decrypt", "remove password"],
                icon: IC_UNLOCK,
            },
            ToolDef {
                id: "redact",
                label: "Redact PDF",
                description: "Permanently black out sensitive regions before sharing.",
                color: "#ef4444",
                keywords: &["redact", "blackout", "privacy", "censor", "sensitive"],
                icon: IC_EYE_OFF,
            },
            ToolDef {
                id: "sanitize",
                label: "Sanitize Hidden Metadata",
                description: "Strip author names, tool history, and hidden metadata tags.",
                color: "#14b8a6",
                keywords: &["sanitize", "metadata", "clean", "privacy", "strip"],
                icon: IC_SHIELD,
            },
        ],
    },
    ToolCategory {
        id: "review",
        title: "Review",
        tools: &[
            ToolDef {
                id: "compare",
                label: "Compare Files (Visual Diff)",
                description: "Compare two PDF revisions side by side to spot every change.",
                color: "#f43f5e",
                keywords: &["compare", "diff", "changes", "revisions", "visual"],
                icon: IC_COMPARE,
            },
            ToolDef {
                id: "preflight",
                label: "Preflight Print Audit",
                description: "Inspect fonts, page sizes, color spaces, and print readiness.",
                color: "#f59e0b",
                keywords: &["preflight", "print", "audit", "fonts", "inspect"],
                icon: IC_PRINT,
            },
            ToolDef {
                id: "bookmarks",
                label: "Bookmarks & Outline",
                description: "Browse and jump through the document table of contents.",
                color: "#06b6d4",
                keywords: &["bookmarks", "outline", "toc", "chapters", "navigation"],
                icon: IC_BOOKMARK,
            },
        ],
    },
    ToolCategory {
        id: "ai_spaces",
        title: "AI & Spaces",
        tools: &[
            ToolDef {
                id: "send_to_claude",
                label: "Translate or Summarize with Claude",
                description: "Copy this PDF and open your Claude page, ready to paste.",
                color: "#d97757",
                keywords: &["claude", "translate", "translation", "summarize", "ai", "ask"],
                icon: IC_SPARKLES,
            },
            ToolDef {
                id: "summary",
                label: "Document Summary",
                description: "Extract key sentences, word counts, and reading time.",
                color: "#a855f7",
                keywords: &["summary", "ai", "offline", "key points", "tldr", "insights"],
                icon: IC_SPARKLES,
            },
            ToolDef {
                id: "spaces",
                label: "PDF Spaces",
                description: "Group multiple PDFs to cross-search, summarize, and combine locally.",
                color: "#ec4899",
                keywords: &[
                    "spaces",
                    "multi-file",
                    "collection",
                    "cross-search",
                    "workspace",
                ],
                icon: IC_LAYERS,
            },
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn category(id: &str) -> &'static ToolCategory {
        ALL_TOOLS_CATEGORIES
            .iter()
            .find(|cat| cat.id == id)
            .expect("category exists")
    }

    fn tool_ids(id: &str) -> Vec<&'static str> {
        category(id).tools.iter().map(|tool| tool.id).collect()
    }

    #[test]
    fn categories_follow_the_approved_direction_order() {
        let ids: Vec<&str> = ALL_TOOLS_CATEGORIES.iter().map(|cat| cat.id).collect();
        assert_eq!(
            ids,
            [
                "create",
                "export",
                "edit",
                "organize",
                "sign_secure",
                "review",
                "ai_spaces"
            ]
        );
        let titles: Vec<&str> = ALL_TOOLS_CATEGORIES.iter().map(|cat| cat.title).collect();
        assert_eq!(
            titles,
            [
                "Create",
                "Export",
                "Edit & Annotate",
                "Organize Pages",
                "Sign & Secure",
                "Review",
                "AI & Spaces"
            ]
        );
    }

    #[test]
    fn every_tool_appears_exactly_once_and_stays_findable() {
        let mut seen = HashSet::new();
        for tool in all_tools_flat() {
            assert!(seen.insert(tool.id), "duplicate tool id {}", tool.id);
            assert_eq!(find_tool(tool.id).map(|found| found.id), Some(tool.id));
        }
        assert_eq!(seen.len(), 42);
        assert_eq!(tool_count(), 42);
        for pinned in DEFAULT_PINNED_TOOLS {
            assert!(find_tool(pinned).is_some(), "pinned tool {pinned} missing");
        }
    }

    #[test]
    fn moved_tools_live_in_their_new_categories() {
        assert!(tool_ids("export").contains(&"text"));
        assert!(!tool_ids("review").contains(&"text"));
        assert!(tool_ids("edit").contains(&"forms"));
        assert!(!tool_ids("sign_secure").contains(&"forms"));
        assert!(tool_ids("create").contains(&"ocr"));
        assert!(tool_ids("edit").contains(&"insert_image"));
        assert!(tool_ids("organize").contains(&"insert_blank"));
        assert!(tool_ids("organize").contains(&"insert_from_file"));
        assert_eq!(
            tool_ids("ai_spaces"),
            ["send_to_claude", "summary", "spaces"]
        );
    }
}
